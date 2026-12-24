auto_add_modules()
{
	local arg exclude exclude_dir
	local block_modules=
	local modules=

	if [ "$#" -eq 0 ] ; then
		set -- base net ide scsi block ata dasd firewire mmc usb_storage fb
	fi

	local blockfuncs="ahci_platform_get_resources|ata_scsi_ioctl|scsi_add_host|blk_cleanup_queue"
	blockfuncs="${blockfuncs}|register_mtd_blktrans|scsi_esp_register|register_virtio_device"
	blockfuncs="${blockfuncs}|usb_stor_disconnect|mmc_add_host|sdhci_add_host|scsi_add_host_with_dma"
	blockfuncs="${blockfuncs}|blk_mq_alloc_disk|blk_mq_alloc_request|blk_mq_destroy_queue|blk_cleanup_disk"
	blockfuncs="${blockfuncs}|dw_mc_probe|dw_mci_pltfm_register|nvme_init_ctrl"

	for arg in "$@" ; do
		case "$arg" in
		base)
			modules="$modules btrfs ext2 ext3 ext4 f2fs"
			modules="$modules isofs jfs reiserfs squashfs udf xfs"
			modules="$modules nfs nfsv2 nfsv3 nfsv4"
			modules="$modules af_packet atkbd i8042 psmouse"
			modules="$modules virtio_pci virtio_mmio"

			# Include most USB host and dual-role drivers
			copy_modules_dir kernel/drivers/usb/host \
				hwa-hc.ko sl811_cs.ko sl811-hcd.ko \
				u132-hcd.ko whci-hcd.ko
			modules="$modules =drivers/usb/c67x00"
			modules="$modules =drivers/usb/cdns3"
			modules="$modules =drivers/usb/chipidea"
			modules="$modules =drivers/usb/dwc2"
			modules="$modules =drivers/usb/dwc3"
			modules="$modules =drivers/usb/isp1760"
			modules="$modules =drivers/usb/mtu3"
			modules="$modules =drivers/usb/musb"
			modules="$modules =drivers/usb/renesas_usbhs"
			modules="$modules =drivers/usb/typec"
			# Add onboard_usb_hub so it can be probed before
			# mounts, otherwise it might reset power to a
			# USB disk already mounted as root
			modules="$modules onboard_usb_hub onboard_usb_dev"

			# needed for USB on some Qualcomm devices
			modules="$modules =net/qrtr"

			# Include all keyboard drivers and all HID drivers
			# unless we're sure they don't support keyboards.
			# hid-*ff covers various game controllers with
			# force feedback.
			modules="$modules =drivers/input/keyboard"
			copy_modules_dir kernel/drivers/hid \
				'hid-*ff.ko' hid-a4tech.ko hid-cypress.ko \
				hid-dr.ko hid-elecom.ko hid-gyration.ko \
				hid-icade.ko hid-kensington.ko hid-kye.ko \
				hid-lcpower.ko hid-magicmouse.ko hid-ntrig.ko \
				hid-petalynx.ko hid-picolcd.ko hid-pl.ko \
				hid-ps3remote.ko hid-quanta.ko \
				'hid-roccat-ko*.ko' hid-roccat-pyra.ko \
				hid-saitek.ko hid-sensor-hub.ko hid-sony.ko \
				hid-speedlink.ko hid-tivo.ko hid-twinhan.ko \
				hid-uclogic.ko hid-wacom.ko hid-waltop.ko \
				hid-wiimote.ko hid-zydacron.ko
			modules="$modules =drivers/input/serio"
			modules="$modules =drivers/tty/serial"

			# Any of these might be needed by other drivers
			modules="$modules =drivers/bus"
			modules="$modules =drivers/clk"
			modules="$modules =drivers/devfreq"
			modules="$modules =drivers/dma"
			modules="$modules =drivers/extcon"
			modules="$modules =drivers/gpio"
			modules="$modules =drivers/hwspinlock"
			modules="$modules =drivers/interconnect"
			modules="$modules =drivers/i2c/busses"
			modules="$modules =drivers/i2c/muxes"
			modules="$modules =drivers/mailbox"
			modules="$modules =drivers/memory"
			modules="$modules =drivers/mfd"
			modules="$modules =drivers/nvmem"
			modules="$modules =drivers/pci/controller"
			modules="$modules =drivers/phy"
			modules="$modules =drivers/platform/chrome"
			modules="$modules =drivers/power"
			modules="$modules =drivers/pinctrl"
			modules="$modules =drivers/regulator"
			modules="$modules =drivers/reset"
			modules="$modules =drivers/rpmsg"
			modules="$modules =drivers/soc"
			modules="$modules =drivers/spi"
			modules="$modules =drivers/spmi"
			modules="$modules =drivers/usb/phy"
			modules="$modules =drivers/watchdog"

			# Needed for periodic fsck
			modules="$modules =drivers/rtc"
		;;
		net)
			exclude="cdc_mbim|ipheth|qmi_wwan|sierra_net|tun|veth|xen-netback"
			exclude_dir="isdn|net/(802|ethernet|llc|phy|team)|uwb|wan|wireless"
			_call_dracut_install -P "/((${exclude})\.ko|(${exclude_dir})/)" \
				-s "eth_type_trans|register_virtio_device|usbnet_open" \
				"=drivers/net"
			modules="$modules =drivers/net/ethernet =drivers/net/mdio"
			modules="$modules =drivers/net/phy cdc_eem ch9200 ipvlan"
			modules="$modules netconsole r8153_ecm"
		;;
		ide)
			modules="$modules =drivers/ide"
		;;
		mmc)
			modules="$modules =drivers/mmc"
		;;
		scsi)
			_call_dracut_install -s "${blockfuncs}|iscsi_register_transport" \
				"=drivers/message/fusion" "=drivers/s390/scsi" "=drivers/scsi"
			# The following modules are not covered by the symbol filter
			# in the previous call but should be included anyway.
			modules="$modules cxgb3i cxgb4i scsi_dh_alua scsi_dh_emc"
			modules="$modules scsi_dh_rdac scsi_transport_srp"
		;;
		ata)
			block_modules="$block_modules =drivers/ata"
		;;
		block)
			block_modules="$block_modules =drivers/block =drivers/nvme"
			modules="$modules =drivers/ufs"
			modules="$modules vmd"
		;;
		ubi)
			modules="$modules deflate zlib lzo ubi ubifs"
		;;
		firewire)
			modules="$modules firewire-ohci firewire-sbp2"
		;;
		dasd)
			modules="$modules dasd_diag_mod dasd_eckd_mod dasd_fba_mod"
		;;
		usb_storage)
			modules="$modules =drivers/usb/storage"
		;;
		fb)
			# For machines that don't have a generic framebuffer device.
			modules="$modules rockchipdrm pwm-cros-ec pwm_bl pwm-rockchip panel-simple"
			modules="$modules analogix-anx6345 pwm-sun4i sun4i-drm sun8i-mixer panel-edp"
			modules="$modules mediatek-drm pwm-mtk-disp anx7625 parade_ps8640 msm"
			# For panel/backlight on MNT Reform 2
			modules="$modules pwm_imx27 nwl-dsi ti-sn65dsi86 imx-dcss"
			modules="$modules mux-mmio mxsfb"
		;;
		esac
	done

	# shellcheck disable=SC2086
	manual_add_modules $modules
	if [ -n "$block_modules" ]; then
		# shellcheck disable=SC2086
		_call_dracut_install -s "${blockfuncs}" $block_modules
	fi
}
