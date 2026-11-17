set sh1 to "launchctl bootout system/com.carriez.IzzbieDesk_service >/dev/null 2>&1 || launchctl unload -w /Library/LaunchDaemons/com.carriez.IzzbieDesk_service.plist >/dev/null 2>&1 || true;"
set sh2 to "launchctl unload -w /Library/LaunchAgents/com.carriez.IzzbieDesk_server.plist >/dev/null 2>&1 || true;"
set sh3 to "/bin/rm -f /Library/LaunchDaemons/com.carriez.IzzbieDesk_service.plist /Library/LaunchAgents/com.carriez.IzzbieDesk_server.plist;"

set sh to sh1 & sh2 & sh3
do shell script sh with prompt "IzzbieDesk wants to unload daemon" with administrator privileges
