# === VLAN
/ip firewall address-list add list=AUTO-LOCAL address=192.168.10.0/24
/ip firewall address-list add list=AUTO-INET address=192.168.10.0/24
/ip firewall address-list add list=AUTO-LOCAL address=10.20.0.0/24
/ip firewall address-list add list=AUTO-INET address=10.20.0.0/24
/interface bridge port set [find where interface=ether4] pvid=10 ingress-filtering=yes frame-types=admit-only-untagged-and-priority-tagged
/interface vlan add name=vlan10 interface=bridge-LAN vlan-id=10
/interface list member add list=LAN interface=vlan10
/ip address add address=192.168.10.1/24 interface=vlan10
/ip pool add name=pool-vlan10 ranges=192.168.10.100-192.168.10.249
/ip dhcp-server add name=dhcp-vlan10 interface=vlan10 address-pool=pool-vlan10 lease-time=1d disabled=no
/ip dhcp-server network add address=192.168.10.0/24 gateway=192.168.10.1 dns-server=192.168.10.1
/interface bridge vlan add bridge=bridge-LAN vlan-ids=10 tagged=bridge-LAN untagged=ether4 comment="Auto VLAN 10"
# === PPPoE Server
:foreach autoBp in=[/interface bridge port find where interface=ether5] do={ /interface bridge port remove $autoBp }
/ip pool add name=pool-PPPoE ranges=10.20.0.10-10.20.0.250
/ppp profile add name=PPPOE-PROFILE-1 local-address=10.20.0.1 remote-address=pool-PPPoE dns-server=1.1.1.1,8.8.8.8 interface-list=LAN only-one=yes rate-limit="10M/20M" insert-queue-before=first
/ppp secret add name="lab-user" password="x;y" profile=PPPOE-PROFILE-1 service=pppoe
/interface pppoe-server server add interface=ether5 service-name="MIKROTIK-PPPOE" default-profile=PPPOE-PROFILE-1 one-session-per-host=yes authentication=chap,mschap2 disabled=no
# === QoS (PCQ)
/queue type add name=auto-pcq-up kind=pcq pcq-classifier=src-address pcq-rate=0
/queue type add name=auto-pcq-down kind=pcq pcq-classifier=dst-address pcq-rate=0
/queue simple add name=Auto-FairShare target=192.168.1.0/24,192.168.10.0/24,10.20.0.0/24 max-limit=100M/500M queue=auto-pcq-up/auto-pcq-down comment="Shared cap; PCQ fairness"
# === Bật vlan-filtering
/interface bridge set bridge-LAN vlan-filtering=yes
