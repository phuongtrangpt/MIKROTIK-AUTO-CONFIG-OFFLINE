# === PPPoE Server
/ip firewall address-list add list=AUTO-LOCAL address=10.20.0.0/24
/ip firewall address-list add list=AUTO-INET address=10.20.0.0/24
:foreach autoBp in=[/interface bridge port find where interface=ether5] do={ /interface bridge port remove $autoBp }
/ip pool add name=pool-PPPoE ranges=10.20.0.10-10.20.0.250
/ppp profile add name=PPPOE-PROFILE-1 local-address=10.20.0.1 remote-address=pool-PPPoE dns-server=1.1.1.1,8.8.8.8 interface-list=LAN only-one=yes rate-limit="10M/20M" insert-queue-before=first
/ppp secret add name="lab-user" password="x;y" profile=PPPOE-PROFILE-1 service=pppoe
/interface pppoe-server server add interface=ether5 service-name="MIKROTIK-PPPOE" default-profile=PPPOE-PROFILE-1 one-session-per-host=yes authentication=chap,mschap2 disabled=no
