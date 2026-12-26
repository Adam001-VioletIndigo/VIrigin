#!/system/bin/sh
# On-device packing for VIrigin Rec TB330FU. Run from /data/local/tmp/virigin:
#   sh pack.sh
set -e
cd /data/local/tmp/virigin
chmod 0755 skyward-pack skyward system-init
./skyward-pack recovery \
  --stock boot_stock_tb330fu.img \
  --binary skyward \
  --system-init system-init \
  --config tb330fu.toml \
  --font vivoSans-Bold.ttf \
  --font-license vivoSans-License.txt \
  --mono vivoSans-Bold.ttf \
  --mono-license vivoSans-License.txt \
  --vendor-dir vendor_tree \
  --vendor-files vendor/bin/teei_daemon,vendor/bin/hw/android.hardware.keymaster@4.1-service.beanpod,vendor/bin/hw/android.hardware.gatekeeper@1.0-service,vendor/lib64/libteei_daemon_vfs.so,vendor/lib64/libkeymaster_messages.so,vendor/lib64/libkeymaster4.so,vendor/lib64/libkeymaster41.so,vendor/lib64/libkeymaster4_1support.so,vendor/lib64/libTEECommon.so,vendor/lib64/android.hardware.keymaster@4.0.so,vendor/lib64/android.hardware.keymaster@4.1.so,vendor/lib64/android.hardware.gatekeeper@1.0.so,thh_placeholder \
  --keymaster-rc tb330fu_virigin.rc \
  --vintf-entries vintf_entries.xml \
  --security-props "$(tr '\n' ' ' < security_props.txt 2>/dev/null || cat security_props.txt)" \
  --trim \
  --out TB330FU_virigin_unsigned.img || \
./skyward-pack recovery \
  --stock boot_stock_tb330fu.img \
  --binary skyward \
  --system-init system-init \
  --config tb330fu.toml \
  --font vivoSans-Bold.ttf \
  --font-license vivoSans-License.txt \
  --mono vivoSans-Bold.ttf \
  --mono-license vivoSans-License.txt \
  --vendor-dir vendor_tree \
  --keymaster-rc tb330fu_virigin.rc \
  --vintf-entries vintf_entries.xml \
  --security-props "ro.build.version.security_patch=2025-10-01\nro.vendor.build.security_patch=2025-10-01\nro.build.version.release=12" \
  --trim \
  --out TB330FU_virigin_unsigned.img
echo DONE
