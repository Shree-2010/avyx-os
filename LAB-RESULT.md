PASS  1 plain grub-install result: userspace=True secureboot=enabled root=root_on_luks prompts_answered=1 stopped=marker done
PASS  2 after signed-boot-chain step: userspace=True secureboot=enabled root=root_on_luks prompts_answered=1 stopped=marker done
PASS  3 wrong passphrase rejected: prompts_answered=3 userspace=False stopped=three wrong passphrases typed and the system did not start
PASS  4 unsigned loader refused under Secure Boot: {"refused_by_secure_boot": true, "unsigned_loader_started_with_secure_boot_off": true, "unsigned_loader_started_with_secure_boot_on": false}
