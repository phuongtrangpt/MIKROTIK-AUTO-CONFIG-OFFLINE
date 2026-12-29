# === QoS (PCQ)
/queue type add name=auto-pcq-up kind=pcq pcq-classifier=src-address pcq-rate=0
/queue type add name=auto-pcq-down kind=pcq pcq-classifier=dst-address pcq-rate=0
/queue simple add name=Auto-FairShare target=192.168.1.0/24,192.168.10.0/24,10.20.0.0/24 max-limit=100M/500M queue=auto-pcq-up/auto-pcq-down comment="Shared cap; PCQ fairness"
