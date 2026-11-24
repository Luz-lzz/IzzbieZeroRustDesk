on run {source_app, daemon_file, agent_file, user}
  -- Keep the complete first-install transaction behind one authorization prompt.
  -- The marker returned by the shell is a machine-readable result for callers;
  -- user-facing diagnostics remain in the service log.
  set target_app to "/Applications/IzzbieDesk.app"
  set target_parent to "/Applications"
  set staging_template to "/Applications/.IzzbieDesk.install.XXXXXX"
  set daemon_path to "/Library/LaunchDaemons/com.carriez.IzzbieDesk_service.plist"
  set agent_path to "/Library/LaunchAgents/com.carriez.IzzbieDesk_server.plist"
  set daemon_label to "com.carriez.IzzbieDesk_service"
  set agent_label to "com.carriez.IzzbieDesk_server"
  set prefs_dir to "/Users/" & user & "/Library/Preferences/com.carriez.IzzbieDesk/"
  set root_prefs_dir to "/var/root/Library/Preferences/com.carriez.IzzbieDesk/"
  set source_app_q to quoted form of source_app
  set target_app_q to quoted form of target_app
  set target_parent_q to quoted form of target_parent
  set staging_template_q to quoted form of staging_template
  set prefs_toml to quoted form of (prefs_dir & "IzzbieDesk.toml")
  set prefs2_toml to quoted form of (prefs_dir & "IzzbieDesk2.toml")
  set root_prefs_dir_q to quoted form of root_prefs_dir
  set daemon_path_q to quoted form of daemon_path
  set agent_path_q to quoted form of agent_path

  set sh1 to "staging_dir=''; cleanup() { trap - 0 1 2 15; if [ -n \"$staging_dir\" ]; then /bin/rm -rf \"$staging_dir\"; fi; }; app_invalid() { echo IZZBIE_APP_INVALID; exit 0; }; trap cleanup 0; trap app_invalid 1 2 15; validate_app() { app=\"$1\"; info=\"$app/Contents/Info.plist\"; [ -d \"$app\" ] && [ ! -L \"$app\" ] || return 1; [ -f \"$info\" ] && [ ! -L \"$info\" ] || return 1; bundle_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' \"$info\" 2>/dev/null) || return 1; [ \"$bundle_id\" = 'net.izzbie.IzzbieDesk' ] || return 1; bundle_executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' \"$info\" 2>/dev/null) || return 1; [ \"$bundle_executable\" = 'IzzbieDesk' ] || return 1; executable=\"$app/Contents/MacOS/$bundle_executable\"; service_executable=\"$app/Contents/MacOS/IzzbieDeskService\"; [ -f \"$executable\" ] && [ ! -L \"$executable\" ] && [ -x \"$executable\" ] || return 1; [ -f \"$service_executable\" ] && [ ! -L \"$service_executable\" ] && [ -x \"$service_executable\" ] || return 1; /usr/bin/codesign --verify --deep --strict \"$app\" >/dev/null 2>&1 || return 1; codesign_details=$(/usr/bin/codesign --display --verbose=4 \"$app\" 2>&1) || return 1; printf '%s\n' \"$codesign_details\" | /usr/bin/grep -Fx 'TeamIdentifier=899GNQRPG7' >/dev/null || return 1; };"
  set sh2 to "target_app=" & target_app_q & "; source_app=" & source_app_q & "; if [ -e \"$target_app\" ] || [ -L \"$target_app\" ]; then :; else staging_dir=$(/usr/bin/mktemp -d " & staging_template_q & ") || app_invalid; staged_app=\"$staging_dir/IzzbieDesk.app\"; /usr/bin/ditto \"$source_app\" \"$staged_app\" || app_invalid; validate_app \"$staged_app\" || app_invalid; /bin/mv -n \"$staged_app\" " & target_parent_q & " || app_invalid; if [ -e \"$staged_app\" ] || [ -L \"$staged_app\" ]; then app_invalid; fi; fi; validate_app \"$target_app\" || app_invalid; /usr/sbin/chown -R root:wheel \"$target_app\" && /bin/chmod -R go-w \"$target_app\" || { echo IZZBIE_INSTALL_ERROR; exit 0; };"
  set sh3 to "printf %s " & quoted form of daemon_file & " > " & daemon_path_q & " && chown root:wheel " & daemon_path_q & " || { echo IZZBIE_PLIST_FAILED; exit 0; };"
  set sh4 to "printf %s " & quoted form of agent_file & " > " & agent_path_q & " && chown root:wheel " & agent_path_q & " || { echo IZZBIE_PLIST_FAILED; exit 0; };"
  set sh5 to "mkdir -p " & root_prefs_dir_q & " || { echo IZZBIE_CONFIG_FAILED; exit 0; };"
  -- A fresh installation may not have both files yet. Existing files are
  -- copied atomically when present; the service initializes missing defaults.
  set sh6 to "if [ -e " & prefs_toml & " ]; then cp -p " & prefs_toml & " " & root_prefs_dir_q & " || { echo IZZBIE_CONFIG_FAILED; exit 0; }; fi; if [ -e " & prefs2_toml & " ]; then cp -p " & prefs2_toml & " " & root_prefs_dir_q & " || { echo IZZBIE_CONFIG_FAILED; exit 0; }; fi;"
  set sh7 to "launchctl bootout system/" & daemon_label & " >/dev/null 2>&1 || true; launchctl bootstrap system " & daemon_path_q & " >/dev/null 2>&1 || { echo IZZBIE_DAEMON_FAILED; exit 0; };"
  -- Bootstrap the per-user agent in the existing GUI domain. LoginWindow
  -- sessions may not expose a gui/<uid> domain, so retain launchctl load as
  -- the compatibility path used by the existing service model.
  set sh8 to "uid=$(id -u " & quoted form of user & " 2>/dev/null || true); if [ -n \"$uid\" ] && launchctl print gui/$uid >/dev/null 2>&1; then agent_domain=gui/$uid; launchctl bootout $agent_domain/" & agent_label & " >/dev/null 2>&1 || true; launchctl bootstrap $agent_domain " & agent_path_q & " >/dev/null 2>&1 || { echo IZZBIE_AGENT_FAILED; exit 0; }; else agent_domain=system; launchctl unload -w " & agent_path_q & " >/dev/null 2>&1 || true; launchctl load -w " & agent_path_q & " >/dev/null 2>&1 || { echo IZZBIE_AGENT_FAILED; exit 0; }; fi; for i in 1 2 3 4 5; do launchctl print $agent_domain/" & agent_label & " >/dev/null 2>&1 && { agent_ok=1; break; }; sleep 1; done; [ \"$agent_ok\" = 1 ] || { echo IZZBIE_AGENT_FAILED; exit 0; };"
  set sh9 to "for i in 1 2 3 4 5; do launchctl print system/" & daemon_label & " >/dev/null 2>&1 && { echo IZZBIE_OK; exit 0; }; sleep 1; done; echo IZZBIE_DAEMON_FAILED"
  set sh to sh1 & sh2 & sh3 & sh4 & sh5 & sh6 & sh7 & sh8 & sh9

  try
    return do shell script sh with prompt "IzzbieDesk wants to install daemon and agent" with administrator privileges
  on error err_msg number err_num
    if err_num is -128 then
      return "IZZBIE_CANCELLED"
    end if
    return "IZZBIE_INSTALL_ERROR|" & err_num & "|" & err_msg
  end try
end run
