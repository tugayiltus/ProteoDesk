set sh1 to "launchctl unload -w /Library/LaunchDaemons/io.github.tugayiltus.ProteoDesk_service.plist;"
set sh2 to "/bin/rm /Library/LaunchDaemons/io.github.tugayiltus.ProteoDesk_service.plist;"
set sh3 to "/bin/rm /Library/LaunchAgents/io.github.tugayiltus.ProteoDesk_server.plist;"

set sh to sh1 & sh2 & sh3
do shell script sh with prompt "ProteoDesk wants to unload daemon" with administrator privileges