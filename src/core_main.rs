#[cfg(target_os = "windows")]
use crate::client::translate;
#[cfg(not(debug_assertions))]
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::platform::breakdown_callback;
use base::config::keys;
#[cfg(not(debug_assertions))]
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use base::platform::register_breakdown_handler;
use hbb_common::{config, log};
#[cfg(windows)]
use tauri_winrt_notification::{Duration, Sound, Toast};

#[macro_export]
macro_rules! my_println{
    ($($arg:tt)*) => {
        #[cfg(not(windows))]
        println!("{}", format_args!($($arg)*));
        #[cfg(windows)]
        crate::platform::message_box(
            &format!("{}", format_args!($($arg)*))
        );
    };
}

pub enum CoreMainAction {
    StartUi(Vec<String>),
    ExitFailure(hbb_common::anyhow::Error),
}

#[cfg(target_os = "macos")]
pub fn start_executable_presence_monitor() {
    let executable = match std::env::current_exe() {
        Ok(executable) => executable,
        Err(error) => {
            log::error!("Failed to get current executable: {error}");
            return;
        }
    };
    if let Err(error) = std::thread::Builder::new()
        .name("executable-presence-check".to_owned())
        .spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            match executable.try_exists() {
                Ok(true) => {}
                Ok(false) => {
                    log::info!(
                        "Current executable {} no longer exists; exiting",
                        executable.display()
                    );
                    std::process::exit(0);
                }
                Err(error) => hbb_common::throttled_log!(
                    std::time::Duration::from_secs(60),
                    warn,
                    "Failed to check current executable {}: {}",
                    executable.display(),
                    error
                ),
            }
        })
    {
        log::error!("Failed to start current executable check: {error}");
    }
}

#[cfg(target_os = "macos")]
fn finish_macos_update(result: hbb_common::ResultType<()>) -> Option<CoreMainAction> {
    match result {
        Ok(()) => None,
        Err(err) => Some(CoreMainAction::ExitFailure(err)),
    }
}

/// shared by flutter and sciter main function
///
/// [Note]
/// If it returns [`None`], then the process will terminate, and flutter gui will not be started.
/// If it returns [`Some`], the action determines whether to start the UI or report failure.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn core_main() -> Option<CoreMainAction> {
    if !crate::common::global_init() {
        return None;
    }
    crate::load_custom_client();
    crate::common::apply_product_identity();
    #[cfg(windows)]
    if !crate::platform::windows::bootstrap() {
        // return None to terminate the process
        return None;
    }
    let mut args = Vec::new();
    let mut flutter_args = Vec::new();
    let mut i = 0;
    let mut _is_elevate = false;
    let mut _is_run_as_system = false;
    let mut _is_quick_support = false;
    let mut _is_flutter_invoke_new_connection = false;
    let mut no_server = false;
    let mut arg_exe = Default::default();
    for arg in std::env::args() {
        if i == 0 {
            arg_exe = arg;
        } else if i > 0 {
            #[cfg(feature = "flutter")]
            if [
                "--connect",
                "--play",
                "--file-transfer",
                "--view-camera",
                "--port-forward",
                "--terminal",
                "--terminal-admin",
                "--rdp",
            ]
            .contains(&arg.as_str())
            {
                _is_flutter_invoke_new_connection = true;
            }
            if arg == "--elevate" {
                _is_elevate = true;
            } else if arg == "--run-as-system" {
                _is_run_as_system = true;
            } else if arg == "--quick_support" {
                _is_quick_support = true;
            } else if arg == "--no-server" {
                no_server = true;
            } else {
                args.push(arg);
            }
        }
        i += 1;
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    if args.is_empty() {
        #[cfg(target_os = "linux")]
        let should_check_start_tray = crate::check_process("--server", false);
        // We can use `crate::check_process("--server", false)` on Windows.
        // Because `--server` process is the System user's process. We can't get the arguments in `check_process()`.
        // We can assume that self service running means the server is also running on Windows.
        #[cfg(target_os = "windows")]
        let should_check_start_tray = crate::platform::is_self_service_running()
            && crate::platform::is_cur_exe_the_installed();
        if should_check_start_tray && !crate::check_process("--tray", true) {
            #[cfg(target_os = "linux")]
            hbb_common::allow_err!(crate::platform::check_autostart_config());
            hbb_common::allow_err!(crate::run_me(vec!["--tray"]));
        }
    }
    #[cfg(not(debug_assertions))]
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    register_breakdown_handler(breakdown_callback);
    #[cfg(target_os = "linux")]
    #[cfg(feature = "flutter")]
    {
        let (k, v) = ("LIBGL_ALWAYS_SOFTWARE", "1");
        if config::option2bool(
            "allow-always-software-render",
            &config::Config::get_option("allow-always-software-render"),
        ) {
            std::env::set_var(k, v);
        } else {
            std::env::remove_var(k);
        }
    }
    #[cfg(windows)]
    if args.contains(&"--connect".to_string()) || args.contains(&"--view-camera".to_string()) {
        base::platform::windows::start_cpu_performance_monitor();
    }
    #[cfg(feature = "flutter")]
    if _is_flutter_invoke_new_connection {
        return core_main_invoke_new_connection(std::env::args()).map(CoreMainAction::StartUi);
    }
    let click_setup = cfg!(windows) && args.is_empty() && crate::common::is_setup(&arg_exe);
    if click_setup && !config::is_disable_installation() {
        args.push("--install".to_owned());
        flutter_args.push("--install".to_string());
    }
    if args.contains(&"--noinstall".to_string()) {
        args.clear();
    }
    // The portable wrapper injects `--install` when its name ends with `install.exe`,
    // including `no-install.exe`. Drop the argument instead of exiting so disabled
    // clients can continue running as portable applications.
    if config::is_disable_installation() {
        args.retain(|arg| arg != "--install");
        flutter_args.retain(|arg| arg != "--install");
    }
    if args.len() > 0 {
        if args[0] == "--version" {
            println!("{}", crate::VERSION);
            return None;
        } else if args[0] == "--build-date" {
            println!("{}", crate::BUILD_DATE);
            return None;
        }
    }
    #[cfg(windows)]
    {
        _is_quick_support |= !crate::platform::is_installed()
            && args.is_empty()
            && (is_quick_support_exe(&arg_exe)
                || config::LocalConfig::get_option("pre-elevate-service") == "Y"
                || (!click_setup && crate::platform::is_elevated(None).unwrap_or(false)));
        crate::portable_service::client::set_quick_support(_is_quick_support);
    }
    let mut log_name = "".to_owned();
    // Keep portable-service logs under a stable directory name.
    let has_portable_service_shmem_arg = args
        .iter()
        .any(|arg| arg.starts_with("--portable-service-shmem-name="));
    if has_portable_service_shmem_arg {
        log_name = "portable-service".to_owned();
    } else if args.len() > 0 && args[0].starts_with("--") {
        let name = args[0].replace("--", "");
        if !name.is_empty() {
            log_name = name;
        }
    }
    hbb_common::init_log(false, &log_name);

    // linux uni (url) go here.
    #[cfg(all(target_os = "linux", feature = "flutter"))]
    if args.len() > 0 && args[0].starts_with(&crate::get_uri_prefix()) {
        return try_send_by_dbus(args[0].clone()).map(CoreMainAction::StartUi);
    }

    #[cfg(windows)]
    if !crate::platform::is_installed()
        && args.is_empty()
        && _is_quick_support
        && !_is_elevate
        && !_is_run_as_system
    {
        use crate::portable_service::client;
        if let Err(e) = client::start_portable_service(client::StartPara::Direct) {
            log::error!("Failed to start portable service: {:?}", e);
        }
    }
    #[cfg(windows)]
    if !crate::platform::is_installed() && (_is_elevate || _is_run_as_system) {
        crate::platform::elevate_or_run_as_system(click_setup, _is_elevate, _is_run_as_system);
        return None;
    }
    if args.is_empty() || crate::common::is_empty_uni_link(&args[0]) {
        #[cfg(target_os = "macos")]
        {
            crate::platform::macos::try_remove_temp_update_dir(None);
        }

        #[cfg(windows)]
        {
            crate::platform::try_remove_temp_update_files();
            hbb_common::config::PeerConfig::preload_peers();
        }
        std::thread::spawn(move || crate::start_server(false, no_server));
    } else {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        // Root CLI management commands must talk to the user `--server` main IPC.
        // Example: `sudo rustdesk --option custom-rendezvous-server` should query the
        // user's IPC instead of root's `/tmp/<app>-0/ipc`; `connect()` still limits this
        // routing to empty-postfix main IPC only.
        let _user_main_ipc_scope = if crate::platform::is_installed()
            && is_root()
            && is_user_main_ipc_scope_cli_command(&args)
        {
            Some(crate::ipc::UserMainIpcScope::new())
        } else {
            None
        };

        #[cfg(windows)]
        {
            use crate::platform;
            if args[0] == "--uninstall" {
                if let Err(err) = platform::uninstall_me(true) {
                    log::error!("Failed to uninstall: {}", err);
                }
                return None;
            } else if args[0] == "--update" {
                if let Err(err) = crate::common::ensure_self_update_enabled() {
                    log::info!("Skipping built-in updater command: {}", err);
                    Toast::new(Toast::POWERSHELL_APP_ID)
                        .title(&config::APP_NAME.read().unwrap())
                        .text1(&translate(err.to_string()))
                        .sound(Some(Sound::Default))
                        .duration(Duration::Short)
                        .show()
                        .ok();
                    return Some(CoreMainAction::ExitFailure(err));
                }
                // The elevated updater cannot delete its running verified copy.
                if let Err(err) = platform::schedule_current_verified_update_file_cleanup() {
                    log::warn!("Failed to schedule verified update file cleanup: {}", err);
                }
                if config::is_disable_installation() {
                    return None;
                }

                let text = match crate::platform::prepare_custom_client_update() {
                    Err(e) => {
                        log::error!("Error preparing custom client update: {}", e);
                        "Update failed!".to_string()
                    }
                    Ok(false) => "Update failed!".to_string(),
                    Ok(true) => match platform::update_me(false) {
                        Ok(_) => "Updated successfully!".to_string(),
                        Err(err) => {
                            log::error!("Failed with error: {err}");
                            "Update failed!".to_string()
                        }
                    },
                };
                Toast::new(Toast::POWERSHELL_APP_ID)
                    .title(&config::APP_NAME.read().unwrap())
                    .text1(&translate(text))
                    .sound(Some(Sound::Default))
                    .duration(Duration::Short)
                    .show()
                    .ok();
                return None;
            } else if args[0] == "--after-install" {
                if let Err(err) = platform::run_after_install() {
                    log::error!("Failed to after-install: {}", err);
                }
                return None;
            } else if args[0] == "--before-uninstall" {
                if let Err(err) = platform::run_before_uninstall() {
                    log::error!("Failed to before-uninstall: {}", err);
                }
                return None;
            } else if args[0] == "--silent-install" {
                if config::is_disable_installation() {
                    return None;
                }
                let (printer_override, debug) = parse_silent_install_args(&args);
                let options = platform::get_silent_install_options(printer_override);
                let res = platform::install_me(options, "".to_owned(), true, debug);
                let text = match res {
                    Ok(_) => translate("Installation Successful!".to_string()),
                    Err(err) => {
                        println!("Failed with error: {err}");
                        translate("Installation failed!".to_string())
                    }
                };
                Toast::new(Toast::POWERSHELL_APP_ID)
                    .title(&config::APP_NAME.read().unwrap())
                    .text1(&text)
                    .sound(Some(Sound::Default))
                    .duration(Duration::Short)
                    .show()
                    .ok();
                return None;
            } else if args[0] == "--uninstall-cert" {
                #[cfg(windows)]
                hbb_common::allow_err!(crate::platform::windows::uninstall_cert());
                return None;
            } else if args[0] == "--install-idd" {
                #[cfg(windows)]
                if crate::virtual_display_manager::is_virtual_display_supported() {
                    hbb_common::allow_err!(
                        crate::virtual_display_manager::rustdesk_idd::install_update_driver()
                    );
                }
                return None;
            } else if args[0] == "--portable-service" {
                crate::platform::elevate_or_run_as_system(
                    click_setup,
                    _is_elevate,
                    _is_run_as_system,
                );
                return None;
            } else if args[0] == "--uninstall-amyuni-idd" {
                #[cfg(windows)]
                hbb_common::allow_err!(
                    crate::virtual_display_manager::amyuni_idd::uninstall_driver()
                );
                return None;
            } else if args[0] == "--install-remote-printer" {
                #[cfg(windows)]
                if crate::platform::is_win_10_or_greater() {
                    match remote_printer::install_update_printer(&crate::get_app_name()) {
                        Ok(_) => {
                            log::info!("Remote printer installed/updated successfully");
                        }
                        Err(e) => {
                            log::error!("Failed to install/update the remote printer: {}", e);
                        }
                    }
                } else {
                    log::error!("Win10 or greater required!");
                }
                return None;
            } else if args[0] == "--uninstall-remote-printer" {
                #[cfg(windows)]
                if crate::platform::is_win_10_or_greater() {
                    remote_printer::uninstall_printer(&crate::get_app_name());
                    log::info!("Remote printer uninstalled");
                }
                return None;
            }
        }
        #[cfg(target_os = "macos")]
        {
            if args[0] == "--update" {
                return finish_macos_update(crate::manual_update::execute_macos_update(&args));
            }
        }
        if args[0] == "--remove" {
            if args.len() == 2 {
                // sleep a while so that process of removed exe exit
                std::thread::sleep(std::time::Duration::from_secs(1));
                std::fs::remove_file(&args[1]).ok();
                return None;
            }
        } else if args[0] == "--tray" {
            if !crate::check_process("--tray", true) {
                crate::tray::start_tray();
            }
            return None;
        } else if args[0] == "--install-service" {
            log::info!("start --install-service");
            #[cfg(target_os = "macos")]
            {
                let result = crate::platform::macos::install_service_sync();
                print_mac_service_result(result);
                std::process::exit(result.exit_code());
            }
            #[cfg(not(target_os = "macos"))]
            crate::platform::install_service();
            return None;
        } else if args[0] == "--uninstall-service" {
            log::info!("start --uninstall-service");
            crate::platform::uninstall_service(false, true);
            return None;
        } else if args[0] == "--service" {
            log::info!("start --service");
            crate::start_os_service();
            return None;
        } else if args[0] == "--remote-access" {
            return handle_remote_access_command(&args);
        } else if args[0] == "--local-settings" {
            return handle_local_settings_command(&args);
        } else if args[0] == "--server" {
            log::info!("start --server with user {}", crate::username());
            #[cfg(target_os = "linux")]
            {
                hbb_common::allow_err!(crate::platform::check_autostart_config());
                std::process::Command::new("pkill")
                    .arg("-f")
                    .arg(&format!("{} --tray", crate::get_app_name().to_lowercase()))
                    .status()
                    .ok();
                hbb_common::allow_err!(crate::run_me(vec!["--tray"]));
            }
            #[cfg(windows)]
            crate::privacy_mode::restore_reg_connectivity(true, false);
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            {
                crate::start_server(true, false);
            }
            #[cfg(target_os = "macos")]
            {
                if !crate::platform::macos::register_current_application_with_launch_services() {
                    log::warn!("Failed to register IzzbieDesk with Launch Services");
                }
                start_executable_presence_monitor();
                let handler = std::thread::spawn(move || crate::start_server(true, false));
                crate::tray::start_tray();
                // prevent server exit when encountering errors from tray
                hbb_common::allow_err!(handler.join());
            }
            return None;
        } else if args[0] == "--import-config" {
            if args.len() == 2 {
                let filepath;
                let path = std::path::Path::new(&args[1]);
                if !path.is_absolute() {
                    let mut cur = std::env::current_dir().unwrap();
                    cur.push(path);
                    filepath = cur.to_str().unwrap().to_string();
                } else {
                    filepath = path.to_str().unwrap().to_string();
                }
                import_config(&filepath);
            }
            return None;
        } else if args[0] == "--password" {
            if is_cli_setting_change_disabled() {
                println!("Settings are disabled!");
                return None;
            }
            if config::Config::is_disable_change_permanent_password() {
                println!("Changing permanent password is disabled!");
                return None;
            }
            if args.len() == 2 {
                if crate::platform::is_installed() && is_root() {
                    if let Err(err) = crate::ipc::set_permanent_password(args[1].to_owned()) {
                        println!("{err}");
                    } else {
                        println!("Done!");
                    }
                } else {
                    println!("Installation and administrative privileges required!");
                }
            }
            return None;
        } else if args[0] == "--set-unlock-pin" {
            if config::Config::is_disable_unlock_pin() {
                println!("Unlock PIN is disabled!");
                return None;
            }
            #[cfg(feature = "flutter")]
            if args.len() == 2 {
                if crate::platform::is_installed() && is_root() {
                    if let Err(err) = crate::ipc::set_unlock_pin(args[1].to_owned(), false) {
                        println!("{err}");
                    } else {
                        println!("Done!");
                    }
                } else {
                    println!("Installation and administrative privileges required!");
                }
            }
            return None;
        } else if args[0] == "--get-id" {
            println!("{}", crate::ipc::get_id());
            return None;
        } else if args[0] == "--set-id" {
            if is_cli_setting_change_disabled() {
                println!("Settings are disabled!");
                return None;
            }
            if config::Config::is_disable_change_id() {
                println!("Changing ID is disabled!");
                return None;
            }
            if args.len() == 2 {
                if crate::platform::is_installed() && is_root() {
                    let old_id = crate::ipc::get_id();
                    let mut res = crate::ui_interface::change_id_shared(args[1].to_owned(), old_id);
                    if res.is_empty() {
                        res = "Done!".to_owned();
                    }
                    println!("{}", res);
                } else {
                    println!("Installation and administrative privileges required!");
                }
            }
            return None;
        } else if args[0] == "--config" {
            if args.len() == 2 && !args[0].contains("host=") {
                if crate::platform::is_installed() && is_root() {
                    // encrypted string used in renaming exe.
                    let name = if args[1].ends_with(".exe") {
                        args[1].to_owned()
                    } else {
                        format!("{}.exe", args[1])
                    };
                    if let Ok(lic) = crate::custom_server::get_custom_server_from_string(&name) {
                        if !lic.host.is_empty() {
                            crate::ui_interface::set_option("key".into(), lic.key);
                            crate::ui_interface::set_option(
                                "custom-rendezvous-server".into(),
                                lic.host,
                            );
                            crate::ui_interface::set_option("api-server".into(), lic.api);
                            crate::ui_interface::set_option("relay-server".into(), lic.relay);
                        }
                    }
                } else {
                    println!("Installation and administrative privileges required!");
                }
            }
            return None;
        } else if args[0] == "--option" {
            if is_cli_setting_change_disabled() {
                println!("Settings are disabled!");
                return None;
            }
            if args.len() == 2 {
                let options = crate::ipc::get_options();
                println!("{}", options.get(&args[1]).unwrap_or(&"".to_owned()));
            } else if args.len() == 3 {
                crate::ipc::set_option(&args[1], &args[2]);
            }
            return None;
        } else if args[0] == "--assign" {
            if crate::common::is_direct_only_product() || config::Config::no_register_device() {
                println!("Cannot assign an unregistrable device!");
            } else if crate::platform::is_installed() && is_root() {
                let max = args.len() - 1;
                let pos = args.iter().position(|x| x == "--token").unwrap_or(max);
                if pos < max {
                    let token = args[pos + 1].to_owned();
                    let id = crate::ipc::get_id();
                    let uuid = crate::encode64(hbb_common::get_uuid());
                    let get_value = |c: &str| {
                        let pos = args.iter().position(|x| x == c).unwrap_or(max);
                        if pos < max {
                            Some(args[pos + 1].to_owned())
                        } else {
                            None
                        }
                    };
                    let user_name = get_value("--user_name");
                    let strategy_name = get_value("--strategy_name");
                    let address_book_name = get_value("--address_book_name");
                    let address_book_tag = get_value("--address_book_tag");
                    let address_book_alias = get_value("--address_book_alias");
                    let address_book_password = get_value("--address_book_password");
                    let address_book_note = get_value("--address_book_note");
                    let device_group_name = get_value("--device_group_name");
                    let note = get_value("--note");
                    let device_username = get_value("--device_username");
                    let device_name = get_value("--device_name");
                    let mut body = serde_json::json!({
                        "id": id,
                        "uuid": uuid,
                    });
                    let header = "Authorization: Bearer ".to_owned() + &token;
                    if user_name.is_none()
                        && strategy_name.is_none()
                        && address_book_name.is_none()
                        && device_group_name.is_none()
                        && note.is_none()
                        && device_username.is_none()
                        && device_name.is_none()
                    {
                        println!(
                            r#"At least one of the following options is required:
  --user_name
  --strategy_name
  --address_book_name
  --device_group_name
  --note
  --device_username
  --device_name"#
                        );
                    } else {
                        if let Some(name) = user_name {
                            body["user_name"] = serde_json::json!(name);
                        }
                        if let Some(name) = strategy_name {
                            body["strategy_name"] = serde_json::json!(name);
                        }
                        if let Some(name) = address_book_name {
                            body["address_book_name"] = serde_json::json!(name);
                            if let Some(name) = address_book_tag {
                                body["address_book_tag"] = serde_json::json!(name);
                            }
                            if let Some(name) = address_book_alias {
                                body["address_book_alias"] = serde_json::json!(name);
                            }
                            if let Some(name) = address_book_password {
                                body["address_book_password"] = serde_json::json!(name);
                            }
                            if let Some(name) = address_book_note {
                                body["address_book_note"] = serde_json::json!(name);
                            }
                        }
                        if let Some(name) = device_group_name {
                            body["device_group_name"] = serde_json::json!(name);
                        }
                        if let Some(name) = note {
                            body["note"] = serde_json::json!(name);
                        }
                        if let Some(name) = device_username {
                            body["device_username"] = serde_json::json!(name);
                        }
                        if let Some(name) = device_name {
                            body["device_name"] = serde_json::json!(name);
                        }
                        let url = crate::ui_interface::get_api_server() + "/api/devices/cli";
                        match crate::post_request_sync(url, body.to_string(), &header) {
                            Err(err) => println!("{}", err),
                            Ok(text) => {
                                if text.is_empty() {
                                    println!("Done!");
                                } else {
                                    println!("{}", text);
                                }
                            }
                        }
                    }
                } else {
                    println!("--token is required!");
                }
            } else {
                println!("Installation and administrative privileges required!");
            }
            return None;
        } else if args[0] == "--deploy" {
            if config::Config::no_register_device() {
                println!("Cannot deploy an unregistrable device!");
            } else if config::is_outgoing_only() {
                println!("Cannot deploy Outgoing-only clients.");
            } else if crate::platform::is_installed() && is_root() {
                let max = args.len() - 1;
                let pos = args.iter().position(|x| x == "--token").unwrap_or(max);
                if pos >= max {
                    println!("--token is required!");
                    return None;
                }
                let token = args[pos + 1].to_owned();
                let get_value = |c: &str| {
                    let pos = args.iter().position(|x| x == c).unwrap_or(max);
                    if pos < max {
                        Some(args[pos + 1].to_owned())
                    } else {
                        None
                    }
                };
                // An empty --id (e.g. an unset var) would deploy a blank id; the Android flow guards this too (#15146).
                let new_id = get_value("--id").filter(|s| !s.is_empty());
                match crate::ui_interface::deploy_device(token, new_id) {
                    crate::ui_interface::DeployResult::Ok => {
                        println!("Device deployed.");
                    }
                    crate::ui_interface::DeployResult::NotEnabled => {
                        println!("Server does not require deployment.");
                        std::process::exit(3);
                    }
                    crate::ui_interface::DeployResult::InvalidInput => {
                        println!("Invalid input.");
                        std::process::exit(5);
                    }
                    crate::ui_interface::DeployResult::IdTaken(id) => {
                        println!(
                            "Id `{}` is already used by another machine on the server.",
                            id
                        );
                        std::process::exit(6);
                    }
                    crate::ui_interface::DeployResult::Error(err) => {
                        println!("{}", err);
                        std::process::exit(1);
                    }
                }
            } else {
                println!("Installation and administrative privileges required!");
            }
            return None;
        } else if args[0] == "--check-hwcodec-config" {
            #[cfg(feature = "hwcodec")]
            crate::ipc::hwcodec_process();
            return None;
        } else if args[0] == "--terminal-helper" {
            // Terminal helper process - runs as user to create ConPTY
            // This is needed because ConPTY has compatibility issues with CreateProcessAsUserW
            #[cfg(target_os = "windows")]
            {
                let helper_args: Vec<String> = args[1..].to_vec();
                if let Err(e) = crate::server::terminal_helper::run_terminal_helper(&helper_args) {
                    log::error!("Terminal helper failed: {}", e);
                }
            }
            return None;
        } else if args[0] == "--cm" {
            // call connection manager to establish connections
            // meanwhile, return true to call flutter window to show control panel
            crate::ui_interface::start_option_status_sync();
        } else if args[0] == "--whiteboard" {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                crate::whiteboard::run();
            }
            return None;
        } else if args[0] == "-gtk-sudo" {
            // rustdesk service kill `rustdesk --` processes
            #[cfg(target_os = "linux")]
            if args.len() > 2 {
                crate::platform::gtk_sudo::exec();
            }
            return None;
        }
    }
    //_async_logger_holder.map(|x| x.flush());
    #[cfg(feature = "flutter")]
    return Some(CoreMainAction::StartUi(flutter_args));
    #[cfg(not(feature = "flutter"))]
    return Some(CoreMainAction::StartUi(args));
}

fn import_config(path: &str) {
    use hbb_common::{config::*, get_exe_time, get_modified_time};
    let path2 = path.replace(".toml", "2.toml");
    let path2 = std::path::Path::new(&path2);
    let path = std::path::Path::new(path);
    log::info!("import config from {:?} and {:?}", path, path2);
    let config: Config = load_path(path.into());
    if config.is_empty() {
        log::info!("Empty source config, skipped");
        return;
    }
    if get_modified_time(&path) > get_modified_time(&Config::file())
        && get_modified_time(&path) < get_exe_time()
    {
        if store_path(Config::file(), config).is_err() {
            log::info!("config written");
        }
    }
    let config2: Config2 = load_path(path2.into());
    if get_modified_time(&path2) > get_modified_time(&Config2::file()) {
        if store_path(Config2::file(), config2).is_err() {
            log::info!("config2 written");
        }
    }
}

const REMOTE_ACCESS_EXIT_INVALID_ARGS: i32 = 2;
const REMOTE_ACCESS_EXIT_UNSUPPORTED: i32 = 3;
const REMOTE_ACCESS_EXIT_CONFIG_FAILED: i32 = 21;
const REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING: i32 = 22;
const DEFAULT_REMOTE_ACCESS_PORT: u16 = 31118;
const REMOTE_ACCESS_SYSTEM_PERMISSIONS: [&str; 2] = [
    "screenRecording",
    "accessibility",
];
const REMOTE_ACCESS_PERMISSION_OPTIONS: [&str; 11] = [
    keys::OPTION_ENABLE_KEYBOARD,
    keys::OPTION_ENABLE_CLIPBOARD,
    keys::OPTION_ENABLE_FILE_TRANSFER,
    keys::OPTION_ENABLE_AUDIO,
    keys::OPTION_ENABLE_CAMERA,
    keys::OPTION_ENABLE_TERMINAL,
    keys::OPTION_ENABLE_TUNNEL,
    keys::OPTION_ENABLE_REMOTE_RESTART,
    keys::OPTION_ENABLE_RECORD_SESSION,
    keys::OPTION_ENABLE_PRIVACY_MODE,
    keys::OPTION_ALLOW_REMOTE_CONFIG_MODIFICATION,
];

fn remote_access_result_json(
    result: &str,
    code: i32,
    error: Option<&str>,
) -> String {
    serde_json::json!({
        "result": result,
        "code": code,
        "error": error,
    })
    .to_string()
}

const LOCAL_SETTINGS_EXIT_INVALID_ARGS: i32 = 2;
const LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED: i32 = 23;
const LOCAL_SETTINGS_EXIT_OPTION_FIXED: i32 = 24;
const LOCAL_SETTINGS_EXIT_INVALID_DIRECTORY: i32 = 25;

fn local_settings_result_json(result: &str, code: i32, error: Option<&str>) -> String {
    serde_json::json!({
        "result": result,
        "code": code,
        "error": error,
    })
    .to_string()
}

fn exit_local_settings_command(result: &str, code: i32) -> ! {
    println!("{result}");
    std::process::exit(code);
}

fn local_settings_status_json() -> String {
    let open_new_connections_in_tabs = config::option2bool(
        keys::OPTION_ENABLE_OPEN_NEW_CONNECTIONS_IN_TABS,
        &config::LocalConfig::get_option_from_file(
            keys::OPTION_ENABLE_OPEN_NEW_CONNECTIONS_IN_TABS,
        ),
    );
    serde_json::json!({
        "result": "success",
        "code": 0,
        "openNewConnectionsInTabs": open_new_connections_in_tabs,
        "videoSaveDirectory": crate::ui_interface::video_save_directory(false),
        "settingsDisabled": is_cli_setting_change_disabled(),
        "openNewConnectionsInTabsFixed": crate::ui_interface::is_option_fixed(
            keys::OPTION_ENABLE_OPEN_NEW_CONNECTIONS_IN_TABS,
        ),
        "videoSaveDirectoryFixed": crate::ui_interface::is_option_fixed(
            keys::OPTION_VIDEO_SAVE_DIRECTORY,
        ),
        "error": serde_json::Value::Null,
    })
    .to_string()
}

fn handle_local_settings_command(args: &[String]) -> Option<CoreMainAction> {
    match args.get(1).map(String::as_str) {
        None if args.len() == 1 => exit_local_settings_command(&local_settings_status_json(), 0),
        Some("set-open-new-connections-in-tabs") if args.len() == 3 => {
            let enabled = match args[2].as_str() {
                "Y" => true,
                "N" => false,
                _ => {
                    exit_local_settings_command(local_settings_result_json(
                        "invalid-arguments",
                        LOCAL_SETTINGS_EXIT_INVALID_ARGS,
                        Some("expected set-open-new-connections-in-tabs <Y|N>"),
                    ).as_str(), LOCAL_SETTINGS_EXIT_INVALID_ARGS);
                }
            };
            let key = keys::OPTION_ENABLE_OPEN_NEW_CONNECTIONS_IN_TABS;
            if is_cli_setting_change_disabled() {
                exit_local_settings_command(&local_settings_result_json(
                    "settings-disabled",
                    LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED,
                    Some("Settings are disabled"),
                ), LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED)
            } else if crate::ui_interface::is_option_fixed(key) {
                exit_local_settings_command(&local_settings_result_json(
                    "option-fixed",
                    LOCAL_SETTINGS_EXIT_OPTION_FIXED,
                    Some("This setting is fixed by policy"),
                ), LOCAL_SETTINGS_EXIT_OPTION_FIXED)
            } else {
                config::LocalConfig::set_option(
                    key.to_owned(),
                    if enabled { "Y" } else { "N" }.to_owned(),
                );
                exit_local_settings_command(&local_settings_result_json("success", 0, None), 0)
            }
        }
        Some("set-video-save-directory") if args.len() == 3 => {
            let value = args[2].trim();
            let path = std::path::Path::new(value);
            let key = keys::OPTION_VIDEO_SAVE_DIRECTORY;
            if is_cli_setting_change_disabled() {
                exit_local_settings_command(&local_settings_result_json(
                    "settings-disabled",
                    LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED,
                    Some("Settings are disabled"),
                ), LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED)
            } else if crate::ui_interface::is_option_fixed(key) {
                exit_local_settings_command(&local_settings_result_json(
                    "option-fixed",
                    LOCAL_SETTINGS_EXIT_OPTION_FIXED,
                    Some("This setting is fixed by policy"),
                ), LOCAL_SETTINGS_EXIT_OPTION_FIXED)
            } else if !path.is_absolute() || !path.is_dir() {
                exit_local_settings_command(&local_settings_result_json(
                    "invalid-directory",
                    LOCAL_SETTINGS_EXIT_INVALID_DIRECTORY,
                    Some("Directory must be an absolute path to an existing directory"),
                ), LOCAL_SETTINGS_EXIT_INVALID_DIRECTORY)
            } else {
                config::LocalConfig::set_option(key.to_owned(), value.to_owned());
                exit_local_settings_command(&local_settings_result_json("success", 0, None), 0)
            }
        }
        Some("set-language") if args.len() == 3 => {
            let lang = match args[2].as_str() {
                "en" | "zh-cn" | "zh-tw" => args[2].as_str(),
                _ => {
                    exit_local_settings_command(
                        &local_settings_result_json(
                            "invalid-arguments",
                            LOCAL_SETTINGS_EXIT_INVALID_ARGS,
                            Some("expected set-language <en|zh-cn|zh-tw>"),
                        ),
                        LOCAL_SETTINGS_EXIT_INVALID_ARGS,
                    );
                }
            };
            let key = keys::OPTION_LANGUAGE;
            if is_cli_setting_change_disabled() {
                exit_local_settings_command(
                    &local_settings_result_json(
                        "settings-disabled",
                        LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED,
                        Some("Settings are disabled"),
                    ),
                    LOCAL_SETTINGS_EXIT_SETTINGS_DISABLED,
                )
            } else if crate::ui_interface::is_option_fixed(key) {
                exit_local_settings_command(
                    &local_settings_result_json(
                        "option-fixed",
                        LOCAL_SETTINGS_EXIT_OPTION_FIXED,
                        Some("This setting is fixed by policy"),
                    ),
                    LOCAL_SETTINGS_EXIT_OPTION_FIXED,
                )
            } else {
                config::LocalConfig::set_option(key.to_owned(), lang.to_owned());
                #[cfg(all(feature = "flutter", not(target_os = "ios")))]
                crate::ui_interface::send_to_cm(&crate::ipc::Data::Language(lang.to_owned()));
                exit_local_settings_command(&local_settings_result_json("success", 0, None), 0)
            }
        }
        _ => exit_local_settings_command(
            &local_settings_result_json(
                "invalid-arguments",
                LOCAL_SETTINGS_EXIT_INVALID_ARGS,
                Some("expected no arguments, set-open-new-connections-in-tabs <Y|N>, set-language <en|zh-cn|zh-tw>, or set-video-save-directory <absolute-directory>"),
            ),
            LOCAL_SETTINGS_EXIT_INVALID_ARGS,
        ),
    }
}

fn parse_remote_access_port(value: &str) -> Option<u16> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<u16>().ok().filter(|port| *port > 0)
}

fn update_remote_access_port_option(
    options: &mut std::collections::HashMap<String, String>,
    port: u16,
) {
    options.insert(keys::OPTION_DIRECT_ACCESS_PORT.to_owned(), port.to_string());
}

fn parse_remote_access_prevent_idle_system_sleep(value: &str) -> Option<bool> {
    match value {
        "Y" => Some(true),
        "N" => Some(false),
        _ => None,
    }
}

fn remote_access_prevent_idle_system_sleep(
    options: &std::collections::HashMap<String, String>,
) -> bool {
    options
        .get(keys::OPTION_PREVENT_IDLE_SYSTEM_SLEEP)
        .is_some_and(|value| value == "Y")
}

fn update_remote_access_prevent_idle_system_sleep_option(
    options: &mut std::collections::HashMap<String, String>,
    enabled: bool,
) {
    options.insert(
        keys::OPTION_PREVENT_IDLE_SYSTEM_SLEEP.to_owned(),
        (if enabled { "Y" } else { "N" }).to_owned(),
    );
}

#[cfg(target_os = "macos")]
fn print_mac_service_result(result: crate::platform::macos::MacServiceInstallResult) {
    let (name, code) = match result {
        crate::platform::macos::MacServiceInstallResult::Success => (
            "success",
            crate::platform::macos::MacServiceInstallResult::EXIT_SUCCESS,
        ),
        crate::platform::macos::MacServiceInstallResult::UserCancelled => (
            "user-cancelled",
            crate::platform::macos::MacServiceInstallResult::EXIT_USER_CANCELLED,
        ),
        crate::platform::macos::MacServiceInstallResult::InstallFailed => (
            "install-failed",
            crate::platform::macos::MacServiceInstallResult::EXIT_INSTALL_FAILED,
        ),
        crate::platform::macos::MacServiceInstallResult::ConfigFailed => (
            "config-failed",
            crate::platform::macos::MacServiceInstallResult::EXIT_CONFIG_FAILED,
        ),
        crate::platform::macos::MacServiceInstallResult::ServiceStartFailed => (
            "service-start-failed",
            crate::platform::macos::MacServiceInstallResult::EXIT_SERVICE_START_FAILED,
        ),
        crate::platform::macos::MacServiceInstallResult::ApplicationMissing => (
            "application-missing",
            crate::platform::macos::MacServiceInstallResult::EXIT_APPLICATION_MISSING,
        ),
        crate::platform::macos::MacServiceInstallResult::InvalidSignature => (
            "invalid-signature",
            crate::platform::macos::MacServiceInstallResult::EXIT_INVALID_SIGNATURE,
        ),
    };
    println!("{}", remote_access_result_json(name, code, None));
}

fn read_remote_access_password() -> Result<String, String> {
    use std::io::Read;

    let max_bytes = (config::ENCRYPT_MAX_LEN.saturating_mul(4).saturating_add(4)) as u64;
    let mut password = String::new();
    std::io::stdin()
        .take(max_bytes)
        .read_to_string(&mut password)
        .map_err(|_| "failed to read fixed password from standard input".to_owned())?;
    if password.is_empty() || password.chars().count() > config::ENCRYPT_MAX_LEN {
        return Err("fixed password is invalid".to_owned());
    }
    Ok(password)
}

#[cfg(not(target_os = "macos"))]
fn handle_remote_access_command(_args: &[String]) -> Option<CoreMainAction> {
    println!(
        "{}",
        remote_access_result_json(
            "unsupported",
            REMOTE_ACCESS_EXIT_UNSUPPORTED,
            Some("remote access management is currently supported only on macOS"),
        )
    );
    std::process::exit(REMOTE_ACCESS_EXIT_UNSUPPORTED);
}

#[cfg(target_os = "macos")]
fn handle_remote_access_command(args: &[String]) -> Option<CoreMainAction> {
    let Some(action) = args.get(1).map(String::as_str) else {
        println!(
            "{}",
            remote_access_result_json(
                "invalid-arguments",
                REMOTE_ACCESS_EXIT_INVALID_ARGS,
                Some("expected enable <port> --password-stdin, disable, set-port <port>, set-prevent-idle-system-sleep <Y|N>, status, permissions, set-permission <option> <Y|N>, request-system-permission <screenRecording|accessibility>, or notify-zero-restarted"),
            )
        );
        std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
    };

    match action {
        "enable" => {
            if args.len() != 4 || args[3] != "--password-stdin" {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected enable <port> --password-stdin"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            let Ok(port) = args[2].parse::<u16>() else {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("port must be between 1 and 65535"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            };
            if port == 0 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("port is invalid"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }

            let password = match read_remote_access_password() {
                Ok(password) => password,
                Err(error) => {
                    println!(
                        "{}",
                        remote_access_result_json(
                            "invalid-arguments",
                            REMOTE_ACCESS_EXIT_INVALID_ARGS,
                            Some(&error),
                        )
                    );
                    std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
                }
            };

            let service_running_before = remote_access_service_running();
            #[cfg(target_os = "macos")]
            {
                if !service_running_before {
                    if let Err(error) = persist_remote_access_config(port, Some(&password), true) {
                        println!(
                            "{}",
                            remote_access_result_json("config-failed", REMOTE_ACCESS_EXIT_CONFIG_FAILED, Some(&error))
                        );
                        std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
                    }
                    let result = crate::platform::macos::install_service_sync();
                    if !result.is_success() {
                        let _ = persist_remote_access_config(0, None, false);
                        print_mac_service_result(result);
                        std::process::exit(result.exit_code());
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                if !service_running_before {
                    if let Err(error) = persist_remote_access_config(port, Some(&password), true) {
                        println!(
                            "{}",
                            remote_access_result_json("config-failed", REMOTE_ACCESS_EXIT_CONFIG_FAILED, Some(&error))
                        );
                        std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
                    }
                    if !crate::platform::install_service() {
                        println!("{}", remote_access_result_json("install-failed", REMOTE_ACCESS_EXIT_UNSUPPORTED, Some("service installation failed")));
                        std::process::exit(REMOTE_ACCESS_EXIT_UNSUPPORTED);
                    }
                }
            }

            if let Err(error) = sync_remote_access_config(port, Some(&password), true) {
                println!(
                    "{}",
                    remote_access_result_json("config-failed", REMOTE_ACCESS_EXIT_CONFIG_FAILED, Some(&error))
                );
                std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
            }
            println!(
                "{}",
                remote_access_result_json("success", 0, None)
            );
            std::process::exit(0);
        }
        "disable" => {
            if args.len() != 2 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected disable"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            if let Err(error) = sync_remote_access_config(0, None, false) {
                println!(
                    "{}",
                    remote_access_result_json("config-failed", REMOTE_ACCESS_EXIT_CONFIG_FAILED, Some(&error))
                );
                std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
            }
            println!(
                "{}",
                remote_access_result_json("success", 0, None)
            );
            std::process::exit(0);
        }
        "set-port" => {
            if args.len() != 3 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected set-port <port>"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            let Some(port) = parse_remote_access_port(&args[2]) else {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("port must be an integer between 1 and 65535"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            };
            if !remote_access_service_running() {
                println!(
                    "{}",
                    remote_access_result_json(
                        "service-not-running",
                        REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING,
                        Some("IzzbieDesk server is not running"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING);
            }
            let mut options = crate::ipc::get_options();
            update_remote_access_port_option(&mut options, port);
            if let Err(error) = crate::ipc::set_options_with_ack(options.clone()) {
                println!(
                    "{}",
                    remote_access_result_json(
                        "config-failed",
                        REMOTE_ACCESS_EXIT_CONFIG_FAILED,
                        Some(&error.to_string()),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
            }
            config::Config::set_options(options);
            println!("{}", remote_access_result_json("success", 0, None));
            std::process::exit(0);
        }
        "set-prevent-idle-system-sleep" => {
            if args.len() != 3 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected set-prevent-idle-system-sleep <Y|N>"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            let Some(enabled) = parse_remote_access_prevent_idle_system_sleep(&args[2]) else {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("prevent idle system sleep value must be Y or N"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            };
            if !remote_access_service_running() {
                println!(
                    "{}",
                    remote_access_result_json(
                        "service-not-running",
                        REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING,
                        Some("IzzbieDesk server is not running"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING);
            }
            let mut options = crate::ipc::get_options();
            update_remote_access_prevent_idle_system_sleep_option(&mut options, enabled);
            if let Err(error) = crate::ipc::set_options_with_ack(options) {
                println!(
                    "{}",
                    remote_access_result_json(
                        "config-failed",
                        REMOTE_ACCESS_EXIT_CONFIG_FAILED,
                        Some(&error.to_string()),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
            }
            println!("{}", remote_access_result_json("success", 0, None));
            std::process::exit(0);
        }
        "permissions" => {
            if args.len() != 2 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected permissions"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            println!(
                "{}",
                remote_access_option_permissions_json(&config::Config::get_options())
            );
            std::process::exit(0);
        }
        "set-permission" => {
            if args.len() != 4 || !REMOTE_ACCESS_PERMISSION_OPTIONS.contains(&args[2].as_str()) {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected set-permission <option> <Y|N>"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            let enabled = match args[3].as_str() {
                "Y" => true,
                "N" => false,
                _ => {
                    println!(
                        "{}",
                        remote_access_result_json(
                            "invalid-arguments",
                            REMOTE_ACCESS_EXIT_INVALID_ARGS,
                            Some("permission value must be Y or N"),
                        )
                    );
                    std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
                }
            };
            if !remote_access_service_running() {
                println!(
                    "{}",
                    remote_access_result_json(
                        "service-not-running",
                        REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING,
                        Some("IzzbieDesk server is not running"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING);
            }
            let mut options = crate::ipc::get_options();
            update_remote_access_permission_options(&mut options, &args[2], enabled);
            if let Err(error) = crate::ipc::set_options_with_ack(options.clone()) {
                println!(
                    "{}",
                    remote_access_result_json(
                        "permission-update-failed",
                        REMOTE_ACCESS_EXIT_CONFIG_FAILED,
                        Some(&error.to_string()),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
            }
            config::Config::set_options(options.clone());
            println!("{}", remote_access_option_permissions_json(&options));
            std::process::exit(0);
        }
        "status" => {
            if args.len() != 2 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected status"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            let system_permissions =
                match crate::ipc::remote_access_system_permissions(1000) {
                    Ok(permissions) => permissions,
                    Err(error) => {
                        log::error!(
                            "Failed to query system permissions through the IzzbieDesk server: {error}"
                        );
                        std::collections::HashMap::new()
                    }
                };
            println!("{}", remote_access_status_json(&system_permissions));
            std::process::exit(0);
        }
        "request-system-permission" => {
            if args.len() != 3 || !REMOTE_ACCESS_SYSTEM_PERMISSIONS.contains(&args[2].as_str()) {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected request-system-permission <screenRecording|accessibility>"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            let request_started =
                match crate::ipc::request_remote_access_system_permission(&args[2], 1000) {
                    Ok(request_started) => request_started,
                    Err(error) => {
                        log::error!(
                            "Failed to request system permission through the IzzbieDesk server: {error}"
                        );
                        false
                    }
                };
            if request_started {
                println!("{}", remote_access_result_json("request-started", 0, None));
                std::process::exit(0);
            }
            println!(
                "{}",
                remote_access_result_json(
                    "request-failed",
                    REMOTE_ACCESS_EXIT_CONFIG_FAILED,
                    Some("system permission request or settings navigation failed"),
                )
            );
            std::process::exit(REMOTE_ACCESS_EXIT_CONFIG_FAILED);
        }
        "notify-zero-restarted" => {
            if args.len() != 2 {
                println!(
                    "{}",
                    remote_access_result_json(
                        "invalid-arguments",
                        REMOTE_ACCESS_EXIT_INVALID_ARGS,
                        Some("expected notify-zero-restarted"),
                    )
                );
                std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
            }
            match crate::ipc::notify_remote_access_zero_launched(1000) {
                Ok(true) => {
                    println!(
                        "{}",
                        remote_access_result_json("restart-scheduled", 0, None)
                    );
                    std::process::exit(0);
                }
                Ok(false) => {
                    println!(
                        "{}",
                        remote_access_result_json("no-restart-needed", 0, None)
                    );
                    std::process::exit(0);
                }
                Err(error) => {
                    log::error!("Failed to notify IzzbieDesk of Zero startup: {error}");
                    println!(
                        "{}",
                        remote_access_result_json(
                            "server-not-running",
                            REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING,
                            Some("IzzbieDesk server did not respond to the Zero startup notification"),
                        )
                    );
                    std::process::exit(REMOTE_ACCESS_EXIT_SERVICE_NOT_RUNNING);
                }
            }
        }
        _ => {
            println!(
                "{}",
                remote_access_result_json(
                    "invalid-arguments",
                    REMOTE_ACCESS_EXIT_INVALID_ARGS,
                    Some("unknown remote access action"),
                )
            );
            std::process::exit(REMOTE_ACCESS_EXIT_INVALID_ARGS);
        }
    }
}

fn remote_access_service_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        return crate::platform::macos::is_installed_daemon(false);
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::platform::is_installed()
    }
}

fn persist_remote_access_config(
    port: u16,
    password: Option<&str>,
    enabled: bool,
) -> Result<(), String> {
    if enabled {
        let password = password.ok_or_else(|| "fixed password is required".to_owned())?;
        if !config::Config::set_permanent_password(password) {
            return Err("fixed password was not saved".to_owned());
        }
    }
    if enabled {
        config::Config::set_option(
            "direct-access-port".to_owned(),
            port.to_string(),
        );
    }
    config::Config::set_option(
        "direct-server".to_owned(),
        if enabled { "Y".to_owned() } else { String::new() },
    );
    if enabled {
        if config::Config::get_option("direct-server") != "Y"
            || config::Config::get_option("direct-access-port") != port.to_string()
            || !config::Config::has_permanent_password()
        {
            return Err("remote access configuration was not persisted".to_owned());
        }
    }
    Ok(())
}

fn sync_remote_access_config(
    port: u16,
    password: Option<&str>,
    enabled: bool,
) -> Result<(), String> {
    if !remote_access_service_running() {
        return Err("IzzbieDesk server is not running".to_owned());
    }
    if enabled {
        let password = password.ok_or_else(|| "fixed password is required".to_owned())?;
        crate::ipc::set_permanent_password(password.to_owned())
            .map_err(|error| error.to_string())?;
    }

    let mut options = crate::ipc::get_options();
    if enabled {
        options.insert("approve-mode".to_owned(), "password-click".to_owned());
        options.insert("direct-access-port".to_owned(), port.to_string());
        options.insert("direct-server".to_owned(), "Y".to_owned());
    } else {
        options.insert("approve-mode".to_owned(), "click".to_owned());
    }
    crate::ipc::set_options_with_ack(options.clone()).map_err(|error| error.to_string())?;
    config::Config::set_options(options);
    Ok(())
}

fn remote_access_service_running() -> bool {
    #[cfg(target_os = "macos")]
    {
        return crate::platform::macos::services_running();
    }
    #[cfg(not(target_os = "macos"))]
    {
        remote_access_service_installed()
    }
}

fn remote_access_port_from_option(value: &str, enabled: bool) -> u16 {
    value
        .parse::<u16>()
        .ok()
        .filter(|port| *port > 0)
        .unwrap_or_else(|| {
            if enabled {
                (config::RENDEZVOUS_PORT + 2) as u16
            } else {
                DEFAULT_REMOTE_ACCESS_PORT
            }
        })
}

fn remote_access_status_json(
    system_permissions: &std::collections::HashMap<String, bool>,
) -> String {
    let installed = remote_access_service_installed();
    let enabled = config::Config::get_option("direct-server") == "Y";
    let port = remote_access_port_from_option(
        &config::Config::get_option("direct-access-port"),
        enabled,
    );
    let permissions = remote_access_permissions_json(system_permissions);
    let service_running = remote_access_service_running();
    let options = if service_running {
        crate::ipc::get_options()
    } else {
        config::Config::get_options()
    };
    serde_json::json!({
        "result": "success",
        "code": 0,
        "installed": installed,
        "enabled": enabled,
        "service": service_running,
        "preventIdleSystemSleep": remote_access_prevent_idle_system_sleep(&options),
        "port": port,
        "permission": if permissions.values().any(|value| value == false) { "missing" } else { "available" },
        "permissions": permissions,
        "error": serde_json::Value::Null,
    })
    .to_string()
}

fn remote_access_option_permissions_json(
    options: &std::collections::HashMap<String, String>,
) -> String {
    let access_mode = match options.get(keys::OPTION_ACCESS_MODE).map(String::as_str) {
        Some("full") => "full",
        Some("view") => "view",
        _ => "custom",
    };
    let permissions = REMOTE_ACCESS_PERMISSION_OPTIONS
        .iter()
        .map(|key| {
            let enabled = match access_mode {
                "full" => true,
                "view" => false,
                _ => config::option2bool(
                    key,
                    options.get(*key).map(String::as_str).unwrap_or_default(),
                ),
            };
            ((*key).to_owned(), serde_json::json!(enabled))
        })
        .collect::<serde_json::Map<_, _>>();
    serde_json::json!({
        "result": "success",
        "code": 0,
        "accessMode": access_mode,
        "permissions": permissions,
        "error": serde_json::Value::Null,
    })
    .to_string()
}

fn materialize_remote_access_permissions(
    options: &mut std::collections::HashMap<String, String>,
) {
    let access_mode = match options.get(keys::OPTION_ACCESS_MODE).map(String::as_str) {
        Some("full") => Some(true),
        Some("view") => Some(false),
        _ => None,
    };
    if let Some(enabled) = access_mode {
        for key in REMOTE_ACCESS_PERMISSION_OPTIONS {
            options.insert(
                key.to_owned(),
                (if enabled { "Y" } else { "N" }).to_owned(),
            );
        }
    }
}

fn update_remote_access_permission_options(
    options: &mut std::collections::HashMap<String, String>,
    option: &str,
    enabled: bool,
) {
    materialize_remote_access_permissions(options);
    options.insert(
        option.to_owned(),
        (if enabled { "Y" } else { "N" }).to_owned(),
    );
    options.insert(keys::OPTION_ACCESS_MODE.to_owned(), "custom".to_owned());
}

#[cfg(test)]
mod remote_access_tests {
    use super::{
        materialize_remote_access_permissions, parse_remote_access_port,
        parse_remote_access_prevent_idle_system_sleep, remote_access_option_permissions_json,
        remote_access_port_from_option, remote_access_prevent_idle_system_sleep,
        update_remote_access_permission_options, update_remote_access_port_option,
        update_remote_access_prevent_idle_system_sleep_option,
        DEFAULT_REMOTE_ACCESS_PORT, REMOTE_ACCESS_PERMISSION_OPTIONS,
    };
    use base::config::keys;

    fn permission_payload(options: &[(&str, &str)]) -> serde_json::Value {
        let options: std::collections::HashMap<String, String> = options
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        serde_json::from_str(&remote_access_option_permissions_json(&options)).unwrap()
    }

    #[test]
    fn status_port_matches_configured_and_runtime_fallbacks() {
        assert_eq!(remote_access_port_from_option("31118", true), 31118);
        assert_eq!(
            remote_access_port_from_option("", true),
            (hbb_common::config::RENDEZVOUS_PORT + 2) as u16
        );
        assert_eq!(
            remote_access_port_from_option("", false),
            DEFAULT_REMOTE_ACCESS_PORT
        );
    }

    #[test]
    fn remote_access_port_validation_accepts_only_supported_range() {
        assert_eq!(parse_remote_access_port("1"), Some(1));
        assert_eq!(parse_remote_access_port("65535"), Some(65535));
        for value in ["", "0", "65536", "-1", "+1", "1.5", "port"] {
            assert_eq!(parse_remote_access_port(value), None);
        }
    }

    #[test]
    fn remote_access_port_update_preserves_other_options() {
        let mut options = std::collections::HashMap::from([
            (
                keys::OPTION_DIRECT_ACCESS_PORT.to_owned(),
                "31118".to_owned(),
            ),
            ("direct-server".to_owned(), "Y".to_owned()),
            ("approve-mode".to_owned(), "password-click".to_owned()),
            (keys::OPTION_ENABLE_KEYBOARD.to_owned(), "N".to_owned()),
        ]);

        update_remote_access_port_option(&mut options, 32118);

        assert_eq!(options.len(), 4);
        assert_eq!(
            options
                .get(keys::OPTION_DIRECT_ACCESS_PORT)
                .map(String::as_str),
            Some("32118")
        );
        assert_eq!(options.get("direct-server").map(String::as_str), Some("Y"));
        assert_eq!(
            options.get("approve-mode").map(String::as_str),
            Some("password-click")
        );
        assert_eq!(
            options
                .get(keys::OPTION_ENABLE_KEYBOARD)
                .map(String::as_str),
            Some("N")
        );
    }

    #[test]
    fn prevent_idle_system_sleep_defaults_to_disabled() {
        assert!(!remote_access_prevent_idle_system_sleep(
            &std::collections::HashMap::new()
        ));
    }

    #[test]
    fn prevent_idle_system_sleep_validation_accepts_only_y_or_n() {
        assert_eq!(parse_remote_access_prevent_idle_system_sleep("Y"), Some(true));
        assert_eq!(parse_remote_access_prevent_idle_system_sleep("N"), Some(false));
        for value in ["", "y", "n", "true", "false", "1", "0", " Y", "Y "] {
            assert_eq!(parse_remote_access_prevent_idle_system_sleep(value), None);
        }
    }

    #[test]
    fn prevent_idle_system_sleep_update_preserves_other_options() {
        let original = std::collections::HashMap::from([
            ("direct-server".to_owned(), "Y".to_owned()),
            ("approve-mode".to_owned(), "password-click".to_owned()),
            (keys::OPTION_ENABLE_KEYBOARD.to_owned(), "N".to_owned()),
        ]);
        let mut options = original.clone();

        for enabled in [true, false] {
            update_remote_access_prevent_idle_system_sleep_option(&mut options, enabled);

            assert_eq!(remote_access_prevent_idle_system_sleep(&options), enabled);
            assert_eq!(options.len(), original.len() + 1);
            assert_eq!(
                options
                    .get(keys::OPTION_PREVENT_IDLE_SYSTEM_SLEEP)
                    .map(String::as_str),
                Some(if enabled { "Y" } else { "N" })
            );
            for (key, value) in &original {
                assert_eq!(options.get(key), Some(value));
            }
        }
    }

    #[test]
    fn prevent_idle_system_sleep_status_rejects_unrecognized_values() {
        for value in ["", "N", "y", "true", "1"] {
            let options = std::collections::HashMap::from([(
                keys::OPTION_PREVENT_IDLE_SYSTEM_SLEEP.to_owned(),
                value.to_owned(),
            )]);
            assert!(!remote_access_prevent_idle_system_sleep(&options));
        }
    }

    #[test]
    fn permission_status_defaults_match_settings_semantics() {
        let payload = permission_payload(&[]);
        let permissions = payload["permissions"].as_object().unwrap();

        assert_eq!(payload["result"].as_str(), Some("success"));
        assert_eq!(payload["code"].as_i64(), Some(0));
        assert_eq!(payload["accessMode"].as_str(), Some("custom"));
        assert!(payload["error"].is_null());
        assert_eq!(permissions.len(), REMOTE_ACCESS_PERMISSION_OPTIONS.len());

        for key in REMOTE_ACCESS_PERMISSION_OPTIONS {
            let expected = key != keys::OPTION_ALLOW_REMOTE_CONFIG_MODIFICATION;
            assert_eq!(
                permissions
                    .get(key)
                    .and_then(serde_json::Value::as_bool),
                Some(expected)
            );
        }
    }

    #[test]
    fn permission_status_applies_access_mode_override() {
        for (access_mode, enabled) in [("full", true), ("view", false)] {
            let payload = permission_payload(&[(keys::OPTION_ACCESS_MODE, access_mode)]);
            let permissions = payload["permissions"].as_object().unwrap();

            assert_eq!(payload["accessMode"].as_str(), Some(access_mode));
            for key in REMOTE_ACCESS_PERMISSION_OPTIONS {
                assert_eq!(
                    permissions
                        .get(key)
                        .and_then(serde_json::Value::as_bool),
                    Some(enabled)
                );
            }
        }
    }

    #[test]
    fn permission_status_applies_explicit_custom_values() {
        let payload = permission_payload(&[
            (keys::OPTION_ACCESS_MODE, "custom"),
            (keys::OPTION_ENABLE_KEYBOARD, "N"),
            (keys::OPTION_ENABLE_CLIPBOARD, "Y"),
            (keys::OPTION_ALLOW_REMOTE_CONFIG_MODIFICATION, "Y"),
        ]);
        let permissions = payload["permissions"].as_object().unwrap();

        assert_eq!(payload["accessMode"].as_str(), Some("custom"));
        assert_eq!(permissions[keys::OPTION_ENABLE_KEYBOARD], false);
        assert_eq!(permissions[keys::OPTION_ENABLE_CLIPBOARD], true);
        assert_eq!(
            permissions[keys::OPTION_ALLOW_REMOTE_CONFIG_MODIFICATION],
            true
        );
    }

    #[test]
    fn permission_materialization_preserves_full_and_view_effective_values() {
        for (access_mode, expected) in [("full", "Y"), ("view", "N")] {
            let mut options = std::collections::HashMap::from([
                (keys::OPTION_ACCESS_MODE.to_owned(), access_mode.to_owned()),
                (keys::OPTION_ENABLE_KEYBOARD.to_owned(), "N".to_owned()),
            ]);

            materialize_remote_access_permissions(&mut options);

            for key in REMOTE_ACCESS_PERMISSION_OPTIONS {
                assert_eq!(options.get(key).map(String::as_str), Some(expected));
            }
        }
    }

    #[test]
    fn permission_update_preserves_other_effective_values_and_sets_custom_mode() {
        let mut options = std::collections::HashMap::from([
            (keys::OPTION_ACCESS_MODE.to_owned(), "full".to_owned()),
            (keys::OPTION_ENABLE_KEYBOARD.to_owned(), "N".to_owned()),
        ]);

        update_remote_access_permission_options(
            &mut options,
            keys::OPTION_ENABLE_CLIPBOARD,
            false,
        );

        assert_eq!(
            options.get(keys::OPTION_ACCESS_MODE).map(String::as_str),
            Some("custom")
        );
        for key in REMOTE_ACCESS_PERMISSION_OPTIONS {
            let expected = if key == keys::OPTION_ENABLE_CLIPBOARD {
                "N"
            } else {
                "Y"
            };
            assert_eq!(options.get(key).map(String::as_str), Some(expected));
        }
    }
}

fn remote_access_permissions_json(
    system_permissions: &std::collections::HashMap<String, bool>,
) -> serde_json::Map<String, serde_json::Value> {
    let mut permissions: serde_json::Map<String, serde_json::Value> =
        REMOTE_ACCESS_SYSTEM_PERMISSIONS
            .into_iter()
            .map(|permission| {
                (
                    permission.to_owned(),
                    serde_json::json!(
                        system_permissions
                            .get(permission)
                            .copied()
                            .unwrap_or(false)
                    ),
                )
            })
            .collect();
    #[cfg(target_os = "macos")]
    permissions.insert(
        "inputMonitoring".to_owned(),
        serde_json::json!(crate::platform::macos::is_can_input_monitoring(false)),
    );
    permissions
}

#[cfg(feature = "flutter")]
fn encode_device_id_param(device_id: &str) -> Option<String> {
    if !crate::common::is_valid_untrusted_peer_id(device_id) {
        return None;
    }
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("device_id", device_id);
    Some(query.finish())
}

#[cfg(all(test, feature = "flutter"))]
mod device_id_tests {
    use super::encode_device_id_param;

    #[test]
    fn device_id_param_rejects_invalid_value() {
        assert_eq!(encode_device_id_param(""), None);
        assert_eq!(encode_device_id_param(" "), None);
        assert_eq!(encode_device_id_param("line\nbreak"), None);
        assert_eq!(encode_device_id_param("invalid/id"), None);
    }

    #[test]
    fn device_id_query_value_is_encoded() {
        assert_eq!(
            encode_device_id_param("A&x=1+%"),
            Some("device_id=A%26x%3D1%2B%25".to_owned())
        );
    }
}

/// invoke a new connection
///
/// [Note]
/// this is for invoke new connection from dbus.
/// If it returns [`None`], then the process will terminate, and flutter gui will not be started.
/// If it returns [`Some`], then the process will continue, and flutter gui will be started.
#[cfg(feature = "flutter")]
fn core_main_invoke_new_connection(mut args: std::env::Args) -> Option<Vec<String>> {
    let mut authority = None;
    let mut id = None;
    let mut device_id_param = None;
    let mut param_array = vec![];
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--connect" | "--play" | "--file-transfer" | "--view-camera" | "--port-forward"
            | "--terminal" | "--terminal-admin" | "--rdp" => {
                authority = Some((&arg.to_string()[2..]).to_owned());
                id = args.next();
            }
            "--password" => {
                if let Some(password) = args.next() {
                    param_array.push(format!("password={password}"));
                }
            }
            "--device-id" => {
                let Some(value) = args.next().and_then(|value| encode_device_id_param(&value)) else {
                    return None;
                };
                device_id_param = Some(value);
            }
            "--relay" => {
                param_array.push(format!("relay=true"));
            }
            // inner
            "--switch_uuid" => {
                if let Some(switch_uuid) = args.next() {
                    param_array.push(format!("switch_uuid={switch_uuid}"));
                }
            }
            _ => {}
        }
    }
    if crate::common::is_direct_only_product() && device_id_param.is_none() {
        return None;
    }
    if let Some(device_id_param) = device_id_param {
        param_array.push(device_id_param);
    }
    let mut uni_links = Default::default();
    if let Some(authority) = authority {
        if let Some(mut id) = id {
            let app_name = crate::get_app_name();
            let ext = format!(".{}", app_name.to_lowercase());
            if id.ends_with(&ext) {
                id = id.replace(&ext, "");
            }
            let params = param_array.join("&");
            let params_flag = if params.is_empty() { "" } else { "?" };
            uni_links = format!(
                "{}{}/{}{}{}",
                crate::get_uri_prefix(),
                authority,
                id,
                params_flag,
                params
            );
        }
    }
    if uni_links.is_empty() {
        return None;
    }

    #[cfg(target_os = "linux")]
    return try_send_by_dbus(uni_links);

    #[cfg(windows)]
    {
        use winapi::um::winuser::WM_USER;
        let res = crate::platform::send_message_to_hnwd(
            &crate::platform::FLUTTER_RUNNER_WIN32_WINDOW_CLASS,
            &crate::get_app_name(),
            (WM_USER + 2) as _, // referred from unilinks desktop pub
            uni_links.as_str(),
            false,
        );
        return if res { None } else { Some(Vec::new()) };
    }
    #[cfg(target_os = "macos")]
    {
        return if let Err(_) = crate::ipc::send_url_scheme(uni_links) {
            Some(Vec::new())
        } else {
            None
        };
    }
}

#[cfg(all(target_os = "linux", feature = "flutter"))]
fn try_send_by_dbus(uni_links: String) -> Option<Vec<String>> {
    use crate::dbus::invoke_new_connection;

    match invoke_new_connection(uni_links) {
        Ok(()) => {
            return None;
        }
        Err(err) => {
            log::error!("{}", err.as_ref());
            // return Some to invoke this url by self
            return Some(Vec::new());
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn is_root() -> bool {
    #[cfg(windows)]
    {
        return crate::platform::is_elevated(None).unwrap_or_default()
            || crate::platform::is_root();
    }
    #[allow(unreachable_code)]
    crate::platform::is_root()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn is_user_main_ipc_scope_cli_command(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some("--password")
            | Some("--local-settings")
            | Some("--remote-access")
            | Some("--set-unlock-pin")
            | Some("--get-id")
            | Some("--set-id")
            | Some("--config")
            | Some("--option")
            | Some("--assign")
            | Some("--deploy")
    )
}

#[inline]
fn is_cli_setting_change_disabled() -> bool {
    let option = keys::OPTION_ALLOW_COMMAND_LINE_SETTINGS_WHEN_SETTINGS_DISABLED;
    let allow_command_line_settings =
        config::option2bool(option, &crate::get_builtin_option(option));
    config::is_disable_settings() && !allow_command_line_settings
}

#[cfg(windows)]
fn parse_silent_install_args(args: &[String]) -> (Option<bool>, bool) {
    let mut printer_override = None;
    let mut debug = false;

    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "printer=1" => printer_override = Some(true),
            "printer=0" => printer_override = Some(false),
            "debug" => debug = true,
            _ => {}
        }
    }

    (printer_override, debug)
}

/// Check if the executable is a Quick Support version.
/// Note: This function must be kept in sync with `libs/portable/src/main.rs`.
#[cfg(windows)]
#[inline]
fn is_quick_support_exe(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    exe.contains("-qs-") || exe.contains("-qs.exe") || exe.contains("_qs.exe")
}
