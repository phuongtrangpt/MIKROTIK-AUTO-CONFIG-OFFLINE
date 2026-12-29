# === Đường Internet WAN
/routing table add name=rt_WAN1 fib
/routing table add name=rt_WAN2 fib
/interface vlan add name=vlan-WAN1 interface=ether1 vlan-id=35 disabled=no comment="ISP tagged WAN1"
/interface pppoe-client add name=pppoe-WAN1 interface=vlan-WAN1 user="lab1" password="pa\"ss;[/system reset]" add-default-route=no use-peer-dns=no disabled=no
/interface list member add list=WAN interface=pppoe-WAN1
/interface list member add list=WAN interface=ether2
/ip route add dst-address=1.1.1.1/32 routing-table=main scope=10 target-scope=10 comment="AUTO probe WAN1" gateway=pppoe-WAN1
/ip route add dst-address=0.0.0.0/0 gateway=1.1.1.1 routing-table=main distance=1 target-scope=11 check-gateway=ping comment="Main WAN1"
/ip route add dst-address=0.0.0.0/0 gateway=1.1.1.1@main routing-table=rt_WAN1 distance=1 target-scope=11 check-gateway=ping comment="rt_WAN1 fallback WAN1"
/ip route add dst-address=0.0.0.0/0 gateway=1.1.1.1@main routing-table=rt_WAN2 distance=2 target-scope=11 check-gateway=ping comment="rt_WAN2 fallback WAN1"
/ip dhcp-client add interface=ether2 use-peer-dns=no use-peer-ntp=no disabled=no add-default-route=no script=":local studioRoute [/ip route find where routing-table=main and comment=\"AUTO probe WAN2\"]; :if (\$bound = 1) do={ :local studioGw (\$\"gateway-address\" . \"%ether2\"); :if ([:len \$studioRoute] = 0) do={ /ip route add dst-address=9.9.9.9/32 routing-table=main scope=10 target-scope=10 comment=\"AUTO probe WAN2\" gateway=\$studioGw } else={ /ip route set \$studioRoute gateway=\$studioGw } } else={ /ip route remove [find where routing-table=main and comment=\"AUTO probe WAN2\"] }"
/ip route add dst-address=0.0.0.0/0 gateway=9.9.9.9 routing-table=main distance=2 target-scope=11 check-gateway=ping comment="Main WAN2"
/ip route add dst-address=0.0.0.0/0 gateway=9.9.9.9@main routing-table=rt_WAN1 distance=3 target-scope=11 check-gateway=ping comment="rt_WAN1 fallback WAN2"
/ip route add dst-address=0.0.0.0/0 gateway=9.9.9.9@main routing-table=rt_WAN2 distance=1 target-scope=11 check-gateway=ping comment="rt_WAN2 fallback WAN2"
# === PCC/Failover và Bypass
/ip firewall address-list add list=BYPASS-WAN2 address=192.168.1.50 comment="studio-bypass"
/ip firewall address-list add list=BYPASS-WAN1 address=203.0.113.0/24 comment="studio-bypass"
/ip firewall mangle add chain=prerouting in-interface=pppoe-WAN1 connection-state=new connection-mark=no-mark action=mark-connection new-connection-mark=cm_WAN1 passthrough=yes comment="Inbound WAN1"
/ip firewall mangle add chain=prerouting in-interface=ether2 connection-state=new connection-mark=no-mark action=mark-connection new-connection-mark=cm_WAN2 passthrough=yes comment="Inbound WAN2"
/ip firewall mangle add chain=prerouting in-interface-list=LAN src-address-list=BYPASS-WAN1 dst-address-type=!local dst-address-list=!AUTO-LOCAL connection-state=new connection-mark=no-mark action=mark-connection new-connection-mark=cm_WAN1 passthrough=yes comment="studio-bypass"
/ip firewall mangle add chain=prerouting in-interface-list=LAN src-address-list=BYPASS-WAN2 dst-address-type=!local dst-address-list=!AUTO-LOCAL connection-state=new connection-mark=no-mark action=mark-connection new-connection-mark=cm_WAN2 passthrough=yes comment="studio-bypass"
/ip firewall mangle add chain=prerouting in-interface-list=LAN dst-address-list=BYPASS-WAN1 dst-address-type=!local connection-state=new connection-mark=no-mark action=mark-connection new-connection-mark=cm_WAN1 passthrough=yes comment="studio-bypass"
/ip firewall mangle add chain=prerouting in-interface-list=LAN dst-address-list=BYPASS-WAN2 dst-address-type=!local connection-state=new connection-mark=no-mark action=mark-connection new-connection-mark=cm_WAN2 passthrough=yes comment="studio-bypass"
/ip firewall mangle add chain=prerouting in-interface-list=LAN dst-address-type=!local dst-address-list=!AUTO-LOCAL connection-state=new connection-mark=no-mark per-connection-classifier=both-addresses-and-ports:2/0 action=mark-connection new-connection-mark=cm_WAN1 passthrough=yes comment="PCC cm_WAN1 1/2"
/ip firewall mangle add chain=prerouting in-interface-list=LAN dst-address-type=!local dst-address-list=!AUTO-LOCAL connection-state=new connection-mark=no-mark per-connection-classifier=both-addresses-and-ports:2/1 action=mark-connection new-connection-mark=cm_WAN2 passthrough=yes comment="PCC cm_WAN2 2/2"
/ip firewall mangle add chain=prerouting in-interface-list=LAN dst-address-type=!local dst-address-list=!AUTO-LOCAL connection-mark=cm_WAN1 action=mark-routing new-routing-mark=rt_WAN1 passthrough=no
/ip firewall mangle add chain=prerouting in-interface-list=LAN dst-address-type=!local dst-address-list=!AUTO-LOCAL connection-mark=cm_WAN2 action=mark-routing new-routing-mark=rt_WAN2 passthrough=no
/ip firewall mangle add chain=output dst-address-type=!local connection-mark=cm_WAN1 action=mark-routing new-routing-mark=rt_WAN1 passthrough=no
/ip firewall mangle add chain=output dst-address-type=!local connection-mark=cm_WAN2 action=mark-routing new-routing-mark=rt_WAN2 passthrough=no
