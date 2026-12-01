on run {source_app, daemon_file, agent_file, user}
  -- Keep the complete first-install transaction behind one authorization prompt.
  -- The marker returned by the shell is a machine-readable result for callers;
  -- user-facing diagnostics remain in the service log.
  set host_app to "/Applications/IzzbieZero.app"
  set embedded_app to host_app & "/Contents/SharedSupport/IzzbieDesk.app"
  set daemon_path to "/Library/LaunchDaemons/com.carriez.IzzbieDesk_service.plist"
  set agent_path to "/Library/LaunchAgents/com.carriez.IzzbieDesk_server.plist"
  set daemon_label to "com.carriez.IzzbieDesk_service"
  set agent_label to "com.carriez.IzzbieDesk_server"
  set prefs_dir to "/Users/" & user & "/Library/Preferences/com.carriez.IzzbieDesk/"
  set root_prefs_dir to "/var/root/Library/Preferences/com.carriez.IzzbieDesk/"
  set source_app_q to quoted form of source_app
  set host_app_q to quoted form of host_app
  set embedded_app_q to quoted form of embedded_app
  set prefs_toml to quoted form of (prefs_dir & "IzzbieDesk.toml")
  set prefs2_toml to quoted form of (prefs_dir & "IzzbieDesk2.toml")
  set root_prefs_dir_q to quoted form of root_prefs_dir
  set daemon_path_q to quoted form of daemon_path
  set agent_path_q to quoted form of agent_path

  set sh1 to "app_invalid() { echo IZZBIE_APP_INVALID; exit 0; }; validate_team() { details=$(/usr/bin/codesign --display --verbose=4 \"$1\" 2>&1) || return 1; printf '%s\n' \"$details\" | /usr/bin/grep -Fx 'TeamIdentifier=899GNQRPG7' >/dev/null; }; validate_app() { app=\"$1\"; expected_id=\"$2\"; expected_executable=\"$3\"; info=\"$app/Contents/Info.plist\"; macos=\"$app/Contents/MacOS\"; [ -d \"$app\" ] && [ ! -L \"$app\" ] || return 1; [ -d \"$macos\" ] && [ ! -L \"$macos\" ] || return 1; [ -f \"$info\" ] && [ ! -L \"$info\" ] || return 1; bundle_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' \"$info\" 2>/dev/null) || return 1; [ \"$bundle_id\" = \"$expected_id\" ] || return 1; bundle_executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' \"$info\" 2>/dev/null) || return 1; [ \"$bundle_executable\" = \"$expected_executable\" ] || return 1; executable=\"$macos/$bundle_executable\"; [ -f \"$executable\" ] && [ ! -L \"$executable\" ] && [ -x \"$executable\" ] || return 1; /usr/bin/codesign --verify --deep --strict \"$app\" >/dev/null 2>&1 || return 1; validate_team \"$app\" || return 1; };"
  set sh2 to "source_app=" & source_app_q & "; host_app=" & host_app_q & "; embedded_app=" & embedded_app_q & "; contents=\"$host_app/Contents\"; shared_support=\"$contents/SharedSupport\"; [ -d \"$contents\" ] && [ ! -L \"$contents\" ] && [ -d \"$shared_support\" ] && [ ! -L \"$shared_support\" ] || app_invalid; source_real=$(cd \"$source_app\" 2>/dev/null && /bin/pwd -P) || app_invalid; embedded_real=$(cd \"$embedded_app\" 2>/dev/null && /bin/pwd -P) || app_invalid; [ \"$source_real\" = \"$embedded_real\" ] || app_invalid; validate_app \"$host_app\" 'net.izzbie.IzzbieZero' 'IzzbieZero' || app_invalid; validate_app \"$embedded_app\" 'net.izzbie.IzzbieDesk' 'IzzbieDesk' || app_invalid; service_executable=\"$embedded_app/Contents/MacOS/IzzbieDeskService\"; [ -f \"$service_executable\" ] && [ ! -L \"$service_executable\" ] && [ -x \"$service_executable\" ] || app_invalid; /usr/sbin/chown -R root:wheel \"$host_app\" && /bin/chmod -RN \"$host_app\" && /bin/chmod -R go-w \"$host_app\" || { echo IZZBIE_INSTALL_ERROR; exit 0; }; validate_app \"$host_app\" 'net.izzbie.IzzbieZero' 'IzzbieZero' && validate_app \"$embedded_app\" 'net.izzbie.IzzbieDesk' 'IzzbieDesk' || app_invalid;"
  set sh3 to "daemon_tmp=$(mktemp /tmp/izzbiedesk-daemon.XXXXXX) && printf %s " & quoted form of daemon_file & " > \"$daemon_tmp\" && /usr/bin/install -o root -g wheel -m 0644 \"$daemon_tmp\" " & daemon_path_q & " && /bin/rm -f \"$daemon_tmp\" || { /bin/rm -f \"${daemon_tmp:-}\"; echo IZZBIE_PLIST_FAILED; exit 0; };"
  set sh4 to "agent_tmp=$(mktemp /tmp/izzbiedesk-agent.XXXXXX) && printf %s " & quoted form of agent_file & " > \"$agent_tmp\" && /usr/bin/install -o root -g wheel -m 0644 \"$agent_tmp\" " & agent_path_q & " && /bin/rm -f \"$agent_tmp\" || { /bin/rm -f \"${agent_tmp:-}\"; echo IZZBIE_PLIST_FAILED; exit 0; };"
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
