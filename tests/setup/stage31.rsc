# === Hệ thống và Firewall
/system identity set name="MT-KHACHHANG"
/system clock set time-zone-name=Asia/Ho_Chi_Minh
/ip dns set servers=1.1.1.1,8.8.8.8 allow-remote-requests=yes
/system ntp client set enabled=yes mode=unicast
/system ntp client servers add address="time.google.com"
/system ntp client servers add address="pool.ntp.org"
/ip service set telnet disabled=yes
/ip service set ftp disabled=yes
/ip service set api disabled=yes
/ip service set ssh disabled=no
/ip service set winbox disabled=no
/ip service set www disabled=yes
/ip service set www-ssl disabled=yes
/ipv6 settings set disable-ipv6=yes
/interface list add name=WAN comment="AUTO WAN"
/interface list add name=LAN comment="AUTO LAN"
/interface list add name=MGMT comment="AUTO Management"
/ip firewall address-list add list=AUTO-WINBOX address=198.51.100.2/32
/ip firewall filter add chain=input action=accept connection-state=established,related,untracked comment="Bootstrap established"
/ip firewall filter add chain=input action=accept protocol=tcp dst-port=8291 comment="WinBox always open"
/ip firewall filter add chain=input action=drop connection-state=invalid comment="Bootstrap drop invalid"
/ip firewall filter add chain=input action=accept in-interface-list=WAN protocol=udp src-port=67 dst-port=68 comment="Bootstrap DHCP reply"
/ip firewall filter add chain=input action=drop in-interface-list=WAN comment="Bootstrap block WAN management"
/interface list member add list=LAN interface=bridge-LAN
/interface list member add list=MGMT interface=bridge-LAN
/ip service set winbox disabled=no address=0.0.0.0/0
/ip service set ssh disabled=no address=192.168.1.0/24
/tool mac-server set allowed-interface-list=none
/tool mac-server mac-winbox set allowed-interface-list=MGMT
/tool mac-server ping set enabled=no
/ip neighbor discovery-settings set discover-interface-list=MGMT
/ip firewall address-list add list=AUTO-LOCAL address=192.168.1.0/24
/ip firewall address-list add list=AUTO-INET address=192.168.1.0/24
/ip firewall nat add chain=srcnat out-interface-list=WAN action=masquerade comment="AUTO WAN NAT"
/ip firewall filter add chain=input action=accept protocol=tcp dst-port=8291 comment="WinBox top priority"
/ip firewall filter add chain=input action=accept protocol=icmp
/ip firewall filter add chain=input action=accept in-interface-list=LAN protocol=udp dst-port=53,67
/ip firewall filter add chain=input action=accept in-interface-list=LAN protocol=tcp dst-port=53
/ip firewall filter add chain=input action=accept in-interface=bridge-LAN src-address=192.168.1.0/24 protocol=tcp dst-port=22 comment="Management LAN SSH"
/ip firewall filter add chain=input action=accept in-interface=bridge-LAN src-address=192.168.1.0/24 protocol=tcp dst-port=8729 comment="Management LAN API-SSL"
/ip firewall filter add chain=input action=drop comment="Drop all other input"
/ip firewall filter add chain=forward action=accept connection-state=established,related,untracked
/ip firewall filter add chain=forward action=drop connection-state=invalid
/ip firewall filter add chain=forward action=accept in-interface-list=WAN connection-nat-state=dstnat comment="Port forward from WAN"
/ip firewall filter add chain=forward action=accept in-interface-list=LAN src-address-list=AUTO-INET out-interface-list=WAN comment="Internet for allowed clients"
/ip firewall filter add chain=forward action=drop comment="Default deny forward"
