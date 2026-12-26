# -*- coding: utf-8 -*-
# diag5：在 on early-init 启动持久日志服务（抓 init 全程）+ 强制 adbd + MTK rc + props 修正
import gzip, sys
sys.path.insert(0, r'E:/tmp')
import newc_tool as N

raw = gzip.decompress(open('v4_unpacked/ramdisk','rb').read())
es = N.read_newc(raw)
print('entries', len(es))

# 1) MTK 解密链 rc + 早期日志服务 + 强制 adbd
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

# 2) 日志脚本（常驻循环）
logger = (
 b'#!/system/bin/sh\n'
 b'mkdir -p /metadata/virigin 2>/dev/null\n'
 b'mount -t ext4 /dev/block/by-name/metadata /metadata 2>/dev/null\n'
 b'mkdir -p /metadata/virigin 2>/dev/null\n'
 b'echo "logger alive at $(cat /proc/uptime 2>/dev/null)" >> /metadata/virigin/logger.txt 2>/dev/null\n'
 b'while true; do dmesg > /metadata/virigin/kmsg.txt 2>/dev/null; sleep 3; done\n'
)
N.set_entry(es, 'system/bin/virigin_logger.sh', logger, mode=0o100755, mtime=0)

# 3) prop.default 修正
prop = N.get_entry(es, 'prop.default')['body']
prop = prop.replace(b'ro.build.version.security_patch=2026-05-01', b'ro.build.version.security_patch=2025-02-05')
prop = prop.replace(b'ro.vendor.build.security_patch=2025-09-05', b'ro.vendor.build.security_patch=2025-02-05')
prop = prop.replace(b'ro.build.version.release=16', b'ro.build.version.release=12')
N.set_entry(es, 'prop.default', prop, mode=0o100644, mtime=0)

# 4) 诊断包装器：recovery 输出写 /metadata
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
open('v4_unpacked/ramdisk_diag5.cpio.gz','wb').write(gzip.compress(new_cpio, 9, mtime=0))
print('diag5 ramdisk OK, entries', len(es3))
