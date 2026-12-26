# -*- coding: utf-8 -*-
# final：MTK 解密 rc + 强制 adbd + props 修正 + early-init 日志服务 + recovery 包装器
import gzip, sys
sys.path.insert(0, r'E:/tmp')
import newc_tool as N

raw = gzip.decompress(open('final_unpacked/ramdisk','rb').read())
es = N.read_newc(raw)
print('entries', len(es))

mtk_rc = open(r'F:/Projects/VIrigin/devices/tb330fu/init.recovery.virigin.rc','rb').read().decode()
mtk_rc += '''
on early-init
    start virigin_logger

on boot
    setprop sys.usb.config adb
    start adbd

service virigin_logger /system/bin/virigin_logger.sh
    user root
    seclabel u:r:init:s0
'''
N.set_entry(es, 'init.recovery.virigin.rc', mtk_rc.encode(), mode=0o100644, mtime=0)

logger = (
 b'#!/system/bin/sh\n'
 b'while true; do\n'
 b'  mkdir -p /metadata/virigin 2>/dev/null\n'
 b'  mount -t ext4 /dev/block/by-name/metadata /metadata 2>/dev/null\n'
 b'  dmesg > /metadata/virigin/kmsg.txt 2>/dev/null\n'
 b'  echo "logger tick $(cat /proc/uptime 2>/dev/null)" >> /metadata/virigin/logger.txt 2>/dev/null\n'
 b'  sleep 3\n'
 b'done\n'
)
N.set_entry(es, 'system/bin/virigin_logger.sh', logger, mode=0o100755, mtime=0)

prop = N.get_entry(es, 'prop.default')['body']
prop = prop.replace(b'ro.build.version.security_patch=2026-05-01', b'ro.build.version.security_patch=2025-02-05')
prop = prop.replace(b'ro.vendor.build.security_patch=2025-09-05', b'ro.vendor.build.security_patch=2025-02-05')
prop = prop.replace(b'ro.build.version.release=16', b'ro.build.version.release=12')
N.set_entry(es, 'prop.default', prop, mode=0o100644, mtime=0)

bin_e = N.get_entry(es, 'system/bin/recovery')
assert bin_e is not None and bin_e['mode'] & 0o111
bin_e['name'] = 'system/bin/recovery.real'
wrapper = (
 b'#!/system/bin/sh\n'
 b'mkdir -p /metadata/virigin 2>/dev/null\n'
 b'mount -t ext4 /dev/block/by-name/metadata /metadata 2>/dev/null\n'
 b'mkdir -p /metadata/virigin 2>/dev/null\n'
 b'echo "recovery service started $(cat /proc/uptime 2>/dev/null)" >> /metadata/virigin/logger.txt 2>/dev/null\n'
 b'(while true; do dmesg > /metadata/virigin/kmsg.txt 2>/dev/null; sleep 3; done) &\n'
 b'exec /system/bin/recovery.real >>/metadata/virigin/recovery_out.txt 2>&1\n'
)
N.set_entry(es, 'system/bin/recovery', wrapper, mode=0o100755, mtime=0)

new_cpio = N.write_newc(es)
es3 = N.read_newc(new_cpio)
r = N.get_entry(es3, 'system/bin/recovery'); rl = N.get_entry(es3, 'system/bin/recovery.real')
lg = N.get_entry(es3, 'system/bin/virigin_logger.sh')
assert r['body'].startswith(b'#!/system/bin/sh') and r['mode'] & 0o111
assert rl and rl['mode'] & 0o111 and len(rl['body']) > 10_000_000
assert lg and lg['mode'] & 0o111
assert N.get_entry(es3, 'init.recovery.virigin.rc')['body'].decode().find('virigin_logger') > 0
p = N.get_entry(es3, 'prop.default')['body']
assert b'2025-02-05' in p and b'2026-05-01' not in p
open('final_unpacked/ramdisk_final.cpio.gz','wb').write(gzip.compress(new_cpio, 9, mtime=0))
print('final ramdisk OK, entries', len(es3))
