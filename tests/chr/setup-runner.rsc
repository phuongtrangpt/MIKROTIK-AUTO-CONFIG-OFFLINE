/system script set [find where name=studio-step3] comment="studio:running:1:1:abc"
/system scheduler remove [find where name=studio-setup-boot]
/system scheduler add name=studio-setup-boot start-time=startup on-event="/file remove [find where name~\"^studio-setup-\"]; :if ([/system script get [find where name=studio-step3] comment]~\":running:\") do={ /system script set [find where name=studio-step3] comment=\"studio:error:1:1:abc\" }; /system scheduler remove [find where name=studio-setup-boot]"
:do {
/import file-name=studio-setup-3-1-1.rsc verbose=yes dry-run
/import file-name=studio-setup-3-1-2.rsc verbose=yes dry-run
/import file-name=studio-setup-3-1-1.rsc
/import file-name=studio-setup-3-1-2.rsc
/system script set [find where name=studio-step3] comment="studio:ok:1:1:abc"
} on-error={ /system script set [find where name=studio-step3] comment="studio:error:1:1:abc" }
/file remove [find where name~"^studio-setup-"]
/system scheduler remove [find where name=studio-setup-boot]
