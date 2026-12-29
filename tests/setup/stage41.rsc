# === VLAN
/ip firewall address-list add list=AUTO-LOCAL address=192.168.10.0/24
/ip firewall address-list add list=AUTO-INET address=192.168.10.0/24
/interface bridge port set [find where interface=ether4] pvid=10 ingress-filtering=yes frame-types=admit-only-untagged-and-priority-tagged
/interface vlan add name=vlan10 interface=bridge-LAN vlan-id=10
/interface list member add list=LAN interface=vlan10
/ip address add address=192.168.10.1/24 interface=vlan10
/ip pool add name=pool-vlan10 ranges=192.168.10.100-192.168.10.249
/ip dhcp-server add name=dhcp-vlan10 interface=vlan10 address-pool=pool-vlan10 lease-time=1d disabled=no
/ip dhcp-server network add address=192.168.10.0/24 gateway=192.168.10.1 dns-server=192.168.10.1
/interface bridge vlan add bridge=bridge-LAN vlan-ids=10 tagged=bridge-LAN untagged=ether4 comment="Auto VLAN 10"
# === Bật vlan-filtering
/interface bridge set bridge-LAN vlan-filtering=yes
