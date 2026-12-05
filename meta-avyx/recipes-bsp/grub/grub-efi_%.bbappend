# GRUB for the UEFI boot menu of the AVYX ISO: graphical terminal, PNG backgrounds, gfxmenu themes.
# (names are GRUB module names, they are built into BOOTX64.EFI because the ISO ships no module directory)
GRUB_BUILDIN:append = " all_video video video_fb font gfxterm gfxterm_background gfxmenu png bitmap bitmap_scale gzio"
