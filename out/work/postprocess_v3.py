# -*- coding: utf-8 -*-
# v3 打包镜像后处理：MTK 解密 rc + props 修正 + kmsg 诊断包装器
import gzip, sys
sys.path.insert(0, r'E:/tmp')
import newc_tool as N

raw = gzip.decompress(open('v3_unpacked/ramdisk', 'rb').read())
es = N.read_newc(raw)
print('entries', len(es))

# 1) 换入 MTK 解密链 rc
mtk_rc = open(r'F:/Projects/VIrigin/devices/tb330fu/init.recovery.virigin.rc', 'rb').read()
N.set_entry(es, 'init.recovery.virigin.rc', mtk_rc, mode=0o100644, mtime=0)

# 2) 修正 prop.default（packer 内置 PD2141 值 → TB330FU v2 系统值）
prop = N.get_entry(es, 'prop.default')['body']
before = prop
prop = prop.replace(b'ro.build.version.security_patch=2026-05-01', b'ro.build.version.security_patch=2025-02-05')
prop = prop.replace(b'ro.vendor.build.security_patch=2025-09-05', b'ro.vendor.build.security_patch=2025-02-05')
prop = prop.replace(b'ro.build.version.release=16', b'ro.build.version.release=12')
assert prop != before, 'prop.default 未找到可替换内容'
N.set_entry(es, 'prop.default', prop, mode=0o100644, mtime=0)
print('prop.default patched')

# 3) 诊断包装器：system/bin/recovery → wrapper，二进制改名 recovery.real
bin_e = N.get_entry(es, 'system/bin/recovery')
assert bin_e is not None, 'system/bin/recovery 不存在'
assert bin_e['mode'] & 0o111, 'recovery 无执行位'
bin_e['name'] = 'system/bin/recovery.real'   # 原位改名，保持顺序
wrapper = b'#!/system/bin/sh\nexec /system/bin/recovery.real >>/dev/kmsg 2>&1\n'
N.set_entry(es, 'system/bin/recovery', wrapper, mode=0o100755, mtime=0)
print('wrapper installed')

new_cpio = N.write_newc(es)
es3 = N.read_newc(new_cpio)
r = N.get_entry(es3, 'system/bin/recovery')
rl = N.get_entry(es3, 'system/bin/recovery.real')
assert r is not None and r['body'].startswith(b'#!/system/bin/sh') and r['mode'] & 0o111
assert rl is not None and rl['mode'] & 0o111 and len(rl['body']) > 10_000_000, len(rl['body'])
assert N.get_entry(es3, 'init.recovery.virigin.rc')['body'] == mtk_rc
p = N.get_entry(es3, 'prop.default')['body']
assert b'2025-02-05' in p and b'2026-05-01' not in p and b'2025-09-05' not in p
open('v3_unpacked/ramdisk_patched.cpio.gz', 'wb').write(gzip.compress(new_cpio, 9, mtime=0))
print('patched OK: entries', len(es3), '| recovery.real size', len(rl['body']))
